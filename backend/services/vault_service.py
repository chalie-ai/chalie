import hashlib
import json
import logging
import os
from dataclasses import dataclass, field
from typing import Optional, cast

from contracts.constants.auth import MASTER_USER_ID
from exceptions import VaultLockedError
from services.database import Database
from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)

OUTCOME_UNLOCKED = "unlocked"
OUTCOME_RESTORED = "restored"
OUTCOME_UNRECOVERABLE = "unrecoverable"

_NONCE_SIZE = 12
_DEK_SIZE = 32
_KDF_SALT_SIZE = 32
_KDF_ITERATIONS = 600_000
_KDF_ALGORITHM = "pbkdf2_sha256"
_KEY_FILE_SIZE = 64

_SECURE_DIR_MODE = 0o700
_SECURE_FILE_MODE = 0o400
_BACKUP_RETENTION = 6


@dataclass
class _VaultState:
    """In-memory cache of the plaintext DEK for the current process only."""

    dek: Optional[bytes] = field(default=None)


_vault_state = _VaultState()


@dataclass(frozen=True)
class _VaultKeyMaterial:
    """Password-protected key material for one account's vault wrap."""

    salt: bytes
    kdf_algorithm: str
    kdf_iterations: int
    wrapped_dek: bytes
    nonce: bytes
    created_at: str


def _derive_kek(password: str, salt: bytes, iterations: int = _KDF_ITERATIONS) -> bytes:
    from cryptography.hazmat.primitives.kdf.pbkdf2 import PBKDF2HMAC
    from cryptography.hazmat.primitives import hashes

    kdf = PBKDF2HMAC(
        algorithm=hashes.SHA256(),
        length=_DEK_SIZE,
        salt=salt,
        iterations=iterations,
    )
    return kdf.derive(password.encode("utf-8"))


def _aesgcm_encrypt(key: bytes, nonce: bytes, plaintext: bytes) -> bytes:
    from cryptography.hazmat.primitives.ciphers.aead import AESGCM
    return AESGCM(key).encrypt(nonce, plaintext, None)


def _aesgcm_decrypt(key: bytes, nonce: bytes, ciphertext_tag: bytes) -> bytes:
    from cryptography.hazmat.primitives.ciphers.aead import AESGCM
    return AESGCM(key).decrypt(nonce, ciphertext_tag, None)


class VaultService:
    """Envelope encryption with one password-wrapped DEK copy per account."""

    def initialize(self, user_id: int, password: str) -> None:
        dek = os.urandom(_DEK_SIZE)
        salt = os.urandom(_KDF_SALT_SIZE)
        nonce = os.urandom(_NONCE_SIZE)

        kek = _derive_kek(password, salt)
        wrapped_dek = _aesgcm_encrypt(kek, nonce, dek)

        from services.time_utils import utc_now
        now_iso = utc_now().isoformat()

        km = _VaultKeyMaterial(
            salt, _KDF_ALGORITHM, _KDF_ITERATIONS, wrapped_dek, nonce, now_iso,
        )
        self._persist_vault_config(km, user_id)
        self._write_backup(km, user_id)

        _vault_state.dek = dek
        self._write_key_file(dek, wrapped_dek)
        logger.info(
            "[Vault] Vault initialised — new DEK wrapped "
            "with password-derived KEK; key material backed up"
        )

    def unlock(self, user_id: int, password: str) -> bool:
        from cryptography.exceptions import InvalidTag

        row = self._load_vault_config(user_id)
        if row is None:
            raise RuntimeError(
                "[Vault] vault_config is empty for the account — call "
                "initialize() before unlock()"
            )

        salt = bytes(cast(bytes, row["kdf_salt"]))
        nonce = bytes(cast(bytes, row["dek_nonce"]))
        wrapped_dek = bytes(cast(bytes, row["wrapped_dek"]))
        iterations = cast(int, row["kdf_iterations"])

        kek = _derive_kek(password, salt, iterations)
        try:
            dek = _aesgcm_decrypt(kek, nonce, wrapped_dek)
        except InvalidTag:
            logger.warning(
                "[Vault] unlock() failed — incorrect password "
                "or corrupted vault_config"
            )
            return False

        _vault_state.dek = dek
        if user_id == MASTER_USER_ID:
            self._write_key_file(dek, wrapped_dek)
        logger.info("[Vault] Vault unlocked — DEK cached in memory")
        return True

    def unlock_or_restore(self, user_id: int, password: str) -> str:
        try:
            if self.unlock(user_id, password):
                return OUTCOME_UNLOCKED
            logger.error(
                "[Vault] Live vault_config did not unlock with the verified "
                "password — row is corrupt. Attempting backup recovery."
            )
        except RuntimeError:
            logger.error(
                "[Vault] vault_config row is missing at unlock time. "
                "Attempting backup recovery."
            )

        if self._restore_from_backup(user_id, password):
            return OUTCOME_RESTORED

        logger.error(
            "[Vault] UNRECOVERABLE — the vault key is corrupted and no valid "
            "backup exists. The DEK is permanently lost; encrypted data cannot "
            "be decrypted. The account must be re-onboarded."
        )
        return OUTCOME_UNRECOVERABLE

    def unlock_from_key_file(self) -> bool:
        path = FileMapperService.get_vault_key_path()
        try:
            payload = path.read_bytes()
            if len(payload) != _KEY_FILE_SIZE:
                return False
            row = self._load_vault_config(MASTER_USER_ID)
            if row is None:
                return False
            wrapped_dek = bytes(cast(bytes, row["wrapped_dek"]))
            dek = payload[:_DEK_SIZE]
            if hashlib.sha256(dek + wrapped_dek).digest() != payload[_DEK_SIZE:]:
                logger.warning(
                    "[Vault] Key file does not match vault_config — it belongs "
                    "to another vault; staying locked until a password sign-in "
                    "rewrites it"
                )
                return False
        except Exception as exc:
            logger.warning("[Vault] unlock_from_key_file() failed: %s", exc)
            return False
        _vault_state.dek = dek
        logger.info("[Vault] Vault unlocked from key file %s", path.name)
        return True

    def is_unlocked(self) -> bool:
        return _vault_state.dek is not None

    def add_wrap(self, user_id: int, password: str) -> None:
        dek = _vault_state.dek
        if dek is None:
            raise VaultLockedError("Vault is locked — call unlock() before add_wrap()")
        self._write_wrap(user_id, password, dek)

    def drop_wrap(self, user_id: int) -> None:
        with Database.transaction() as conn:
            conn.execute("DELETE FROM vault_config WHERE user_id = ?", (user_id,))
        for path in FileMapperService.list_vault_backups(user_id):
            try:
                path.unlink(missing_ok=True)
            except OSError as exc:
                logger.warning("[Vault] Could not delete backup %s: %s", path, exc)
        logger.warning("[Vault] Vault wrap for user %d removed", user_id)

    def get_state(self) -> str:
        if self.is_unlocked():
            return "unlocked"
        try:
            row = Database.conn().execute(
                "SELECT 1 FROM vault_config LIMIT 1"
            ).fetchone()
            return "locked" if row is not None else "uninitialized"
        except Exception as exc:
            logger.warning("[Vault] get_state() failed: %s", exc)
            return "uninitialized"

    def lock(self) -> None:
        _vault_state.dek = None
        logger.info("[Vault] Vault locked — DEK cleared from memory")

    def reset(self) -> None:
        with Database.transaction() as conn:
            conn.execute("DELETE FROM vault_config")
        _vault_state.dek = None
        FileMapperService.get_vault_key_path().unlink(missing_ok=True)
        for path in FileMapperService.list_vault_backups(MASTER_USER_ID):
            try:
                path.unlink(missing_ok=True)
            except OSError as exc:
                logger.warning("[Vault] Could not delete backup %s: %s", path, exc)
        logger.warning("[Vault] Vault reset — vault_config and backups removed")

    def encrypt(self, plaintext: bytes) -> bytes:
        if not self.is_unlocked():
            raise VaultLockedError("Vault is locked — call unlock() before encrypting")
        nonce = os.urandom(_NONCE_SIZE)
        ciphertext_tag = _aesgcm_encrypt(cast(bytes, _vault_state.dek), nonce, plaintext)
        return nonce + ciphertext_tag

    def decrypt(self, blob: bytes) -> bytes:
        if not self.is_unlocked():
            raise VaultLockedError("Vault is locked — call unlock() before decrypting")
        nonce = blob[:_NONCE_SIZE]
        ciphertext_tag = blob[_NONCE_SIZE:]
        try:
            return _aesgcm_decrypt(cast(bytes, _vault_state.dek), nonce, ciphertext_tag)
        except Exception as exc:
            raise ValueError(f"Decryption failed: {exc}") from exc

    def encrypt_str(self, s: str) -> bytes:
        return self.encrypt(s.encode("utf-8"))

    def decrypt_str(self, blob: bytes) -> str:
        return self.decrypt(blob).decode("utf-8")

    def _load_vault_config(
        self, user_id: int
    ) -> Optional[dict[str, object]]:
        row = Database.conn().execute(
            "SELECT kdf_salt, kdf_algorithm, kdf_iterations, "
            "wrapped_dek, dek_nonce, created_at, updated_at "
            "FROM vault_config WHERE user_id = ?",
            (user_id,),
        ).fetchone()
        return cast("dict[str, object] | None", row)

    def _persist_vault_config(
        self, km: "_VaultKeyMaterial", user_id: int
    ) -> None:
        with Database.transaction() as conn:
            conn.execute(
                """
                INSERT OR REPLACE INTO vault_config
                    (user_id, kdf_salt, kdf_algorithm, kdf_iterations,
                     wrapped_dek, dek_nonce, created_at, updated_at)
                VALUES
                    (?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (user_id, km.salt, km.kdf_algorithm, km.kdf_iterations,
                 km.wrapped_dek, km.nonce, km.created_at, km.created_at),
            )

    def _write_wrap(self, user_id: int, password: str, dek: bytes) -> None:
        salt = os.urandom(_KDF_SALT_SIZE)
        nonce = os.urandom(_NONCE_SIZE)

        kek = _derive_kek(password, salt)
        wrapped_dek = _aesgcm_encrypt(kek, nonce, dek)

        from services.time_utils import utc_now
        now_iso = utc_now().isoformat()

        km = _VaultKeyMaterial(
            salt, _KDF_ALGORITHM, _KDF_ITERATIONS, wrapped_dek, nonce, now_iso,
        )
        self._persist_vault_config(km, user_id)
        self._write_backup(km, user_id)
        logger.info(
            "[Vault] Vault wrap for user %d set — DEK re-wrapped "
            "with password-derived KEK; key material backed up", user_id
        )

    def _write_key_file(self, dek: bytes, wrapped_dek: bytes) -> None:
        path = FileMapperService.get_vault_key_path()
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            payload = dek + hashlib.sha256(dek + wrapped_dek).digest()
            tmp = path.with_name(path.name + ".tmp")
            tmp.unlink(missing_ok=True)
            fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            try:
                os.write(fd, payload)
                os.fsync(fd)
                os.fchmod(fd, _SECURE_FILE_MODE)
            finally:
                os.close(fd)
            os.replace(tmp, path)
        except OSError as exc:
            logger.error("[Vault] Failed to write key file %s: %s", path.name, exc)

    def _write_backup(self, km: "_VaultKeyMaterial", user_id: int) -> None:
        from services.time_utils import utc_now

        payload = {
            "user_id": user_id,
            "kdf_salt": km.salt.hex(),
            "wrapped_dek": km.wrapped_dek.hex(),
            "dek_nonce": km.nonce.hex(),
            "kdf_algorithm": km.kdf_algorithm,
            "kdf_iterations": km.kdf_iterations,
            "created_at": km.created_at,
        }
        secure_dir = FileMapperService.get_secure_dir()
        secure_dir.mkdir(parents=True, exist_ok=True)
        os.chmod(secure_dir, _SECURE_DIR_MODE)

        stamp = utc_now().strftime("%Y%m%dT%H%M%S%f")
        path = FileMapperService.get_vault_backup_path(user_id, stamp)
        suffix = 1
        while path.exists():
            path = FileMapperService.get_vault_backup_path(user_id, f"{stamp}_{suffix}")
            suffix += 1

        tmp = path.with_name(path.name + ".tmp")
        tmp.write_text(json.dumps(payload, indent=2), encoding="utf-8")
        try:
            os.replace(tmp, path)
        except OSError:
            tmp.unlink(missing_ok=True)
            raise
        os.chmod(path, _SECURE_FILE_MODE)
        logger.info("[Vault] Key material backed up to %s", path.name)

        for stale in FileMapperService.list_vault_backups(user_id)[_BACKUP_RETENTION:]:
            stale.unlink(missing_ok=True)

    def _restore_from_backup(self, user_id: int, password: str) -> bool:
        from cryptography.exceptions import InvalidTag
        from services.time_utils import utc_now

        for path in FileMapperService.list_vault_backups(user_id):
            try:
                data = json.loads(path.read_text(encoding="utf-8"))
                salt = bytes.fromhex(data["kdf_salt"])
                nonce = bytes.fromhex(data["dek_nonce"])
                wrapped_dek = bytes.fromhex(data["wrapped_dek"])
                kdf_algorithm = data["kdf_algorithm"]
                kdf_iterations = int(data["kdf_iterations"])
            except (ValueError, KeyError, OSError) as exc:
                logger.warning(
                    "[Vault] Backup %s is unreadable or malformed: %s", path.name, exc
                )
                continue

            kek = _derive_kek(password, salt, kdf_iterations)
            try:
                dek = _aesgcm_decrypt(kek, nonce, wrapped_dek)
            except InvalidTag:
                logger.warning(
                    "[Vault] Backup %s did not match the password — trying next",
                    path.name,
                )
                continue

            km = _VaultKeyMaterial(
                salt, kdf_algorithm, kdf_iterations, wrapped_dek, nonce,
                utc_now().isoformat(),
            )
            self._persist_vault_config(km, user_id)
            _vault_state.dek = dek
            if user_id == MASTER_USER_ID:
                self._write_key_file(dek, wrapped_dek)
            logger.info(
                "[Vault] Restored vault_config from backup %s — vault unlocked, "
                "no data loss",
                path.name,
            )
            return True

        return False


_vault_service_instance: Optional[VaultService] = None


def get_vault_service() -> VaultService:
    global _vault_service_instance
    if _vault_service_instance is None:
        _vault_service_instance = VaultService()
    return _vault_service_instance