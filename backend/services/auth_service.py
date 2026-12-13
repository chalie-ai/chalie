import json
import logging

from werkzeug.security import check_password_hash

from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)


class AuthService:
    """Master-account login. Database, vault and capability imports are
    function-local: this module is imported before those subsystems are wired."""

    def login(self, username: str, password: str) -> str | None:
        from services.database import Database
        from services.vault_service import (
            get_vault_service, OUTCOME_UNLOCKED, OUTCOME_RESTORED,
        )

        row = Database.conn().execute(
            "SELECT password_hash FROM master_account WHERE username = :username COLLATE NOCASE",
            {"username": username},
        ).fetchone()
        if not row or not check_password_hash(row[0], password):
            return None

        try:
            outcome = get_vault_service().unlock_or_restore(password)
        except Exception as exc:
            logger.error("[Auth] Vault open failed unexpectedly during login: %s", exc)
            return "locked"

        if outcome not in (OUTCOME_UNLOCKED, OUTCOME_RESTORED):
            logger.error(
                "[Auth] Vault did not open (%s) — the account and its key backups "
                "are left intact; this needs operator intervention.", outcome,
            )
            return "locked"

        self._after_unlock()
        return "unlocked"

    def unlock_at_start(self) -> bool:
        try:
            from services.vault_service import get_vault_service
            if not get_vault_service().unlock_from_key_file():
                logger.info("[Auth] Vault stays locked until a password sign-in")
                return False
            return True
        except Exception as exc:
            logger.error("[Auth] Startup key-file unlock failed: %s", exc)
            return False

    def try_login(self) -> bool:
        path = FileMapperService.get_dev_credentials_path()
        if not path.is_file():
            return False

        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            return self.login(data["username"], data["password"]) == "unlocked"
        except Exception as exc:
            logger.error("[Auth] Auto-login from credentials.json failed: %s", exc)
            return False

    def vault_state(self) -> str:
        try:
            from services.vault_service import get_vault_service
            return get_vault_service().get_state()
        except Exception as exc:
            logger.warning("[Auth] vault state check failed: %s", exc)
            return "uninitialized"

    def _after_unlock(self) -> None:
        self._reconnect_capabilities()

        from models.message_queue import MessageQueue
        from controllers.message_processor import MessageProcessor
        for channel in MessageQueue.channels():
            MessageProcessor.drain(channel)

    def _reconnect_capabilities(self) -> None:
        try:
            from capabilities import load_capabilities

            capabilities = load_capabilities()
            reconnected = 0
            for cap in capabilities.values():
                if cap.connect():
                    reconnected += 1
            logger.info(
                "[Auth] Post-unlock capability reconnect: %d/%d capabilities active",
                reconnected,
                len(capabilities),
            )
        except Exception as exc:
            logger.warning("[Auth] Post-unlock capability reconnect failed: %s", exc)
