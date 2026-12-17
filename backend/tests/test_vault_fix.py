import base64
import json
import sqlite3
from collections.abc import Iterator
from pathlib import Path

import pytest

import services.vault_service as _vault_mod
from contracts.constants.auth import MASTER_USER_ID
from services.file_mapper_service import FileMapperService
from services.provider_db_service import ProviderDbService
from services.vault_service import _vault_state


def _backups(secure_dir: Path) -> list[Path]:
    return sorted(secure_dir.glob("vault_backup_*.json"), reverse=True)


@pytest.fixture(autouse=True)
def _reset_vault_singletons() -> Iterator[None]:
    _vault_state.dek = None
    _vault_mod._vault_service_instance = None
    yield
    _vault_state.dek = None
    _vault_mod._vault_service_instance = None


@pytest.fixture
def secure_dir(tmp_path: Path) -> Path:
    return tmp_path / "secure"


@pytest.fixture
def redirect_backup_paths(secure_dir: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(FileMapperService, "_SECURE_DIR", secure_dir)


@pytest.mark.unit
class TestVaultBackupWrite:

    # Bug reported on 2026-06-22: vault backups accumulated unbounded (1200+ files) and got bundled into every instance snapshot
    def test_backups_are_capped_to_the_newest_retention_window(
        self, db: sqlite3.Connection, store: object, redirect_backup_paths: None, secure_dir: Path
    ) -> None:
        cap = _vault_mod._BACKUP_RETENTION
        vault = _vault_mod.get_vault_service()
        for _ in range(cap + 3):
            vault.initialize(MASTER_USER_ID, "strongpassword99")

        backups = _backups(secure_dir)
        assert len(backups) == cap, f"only the newest {cap} backups must be retained, got {len(backups)}"
        assert backups == sorted(secure_dir.glob("vault_backup_*.json"), reverse=True)[:cap]
        for path in backups:
            json.loads(path.read_text(encoding="utf-8"))


@pytest.mark.unit
class TestProviderDecryptTolerance:

    # Bug reported on 2026-04-19: one provider row whose api_key failed to decrypt aborted the whole provider list
    def test_good_provider_returned_when_another_row_has_garbage_key(
        self, db: sqlite3.Connection, store: object
    ) -> None:
        vault = _vault_mod.get_vault_service()
        vault.initialize(MASTER_USER_ID, "correct-password-123")
        vault.unlock(MASTER_USER_ID, "correct-password-123")

        good_key_plaintext = "sk-good-key-abc123"
        good_key_encrypted = base64.b64encode(
            vault.encrypt_str(good_key_plaintext)
        ).decode()

        db.execute(
            "INSERT INTO providers (name, platform, model, api_key) "
            "VALUES (?, ?, ?, ?)",
            ("good-provider", "openai", "gpt-4o", good_key_encrypted),
        )

        db.execute(
            "INSERT INTO providers (name, platform, model, api_key) "
            "VALUES (?, ?, ?, ?)",
            ("bad-provider", "openai", "gpt-4", "NOT_VALID_ENCRYPTED_DATA"),
        )
        db.commit()

        service = ProviderDbService()
        providers = service.get_all_providers()

        names = {p["name"] for p in providers}
        assert "good-provider" in names
        assert "bad-provider" in names

        good = next(p for p in providers if p["name"] == "good-provider")
        bad = next(p for p in providers if p["name"] == "bad-provider")

        assert good["api_key"] == good_key_plaintext
        assert "decrypt_failed" not in good

        assert bad.get("decrypt_failed") is True

    # Bug reported on 2026-04-19: listing providers failed outright while the vault was sealed and keys could not be decrypted
    def test_all_providers_returned_when_vault_is_locked(self, db: sqlite3.Connection, store: object) -> None:
        db.execute(
            "INSERT INTO providers (name, platform, model, api_key) "
            "VALUES (?, ?, ?, ?)",
            ("provider-a", "anthropic", "claude-sonnet", "some-blob"),
        )
        db.execute(
            "INSERT INTO providers (name, platform, model, api_key) "
            "VALUES (?, ?, ?, ?)",
            ("provider-b", "ollama", "llama3", None),
        )
        db.commit()

        service = ProviderDbService()
        providers = service.get_all_providers()

        assert len(providers) == 2
        for p in providers:
            assert p["api_key"] is None