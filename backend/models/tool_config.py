from __future__ import annotations

import base64
import logging
import secrets
from typing import ClassVar

from models.model import Model
from services.database import Database
from services.vault_service import get_vault_service
from exceptions import VaultLockedError

logger = logging.getLogger(__name__)


class ToolConfig(Model):
    """One ``tool_configs`` row, keyed by the ``(user_id, tool_name, config_key)`` triple."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "tool_name", "config_key", "config_value", "created_at", "updated_at",
    )

    @classmethod
    def get_table(cls) -> str:
        return "tool_configs"

    id: str
    user_id: int
    tool_name: str
    config_key: str
    config_value: str
    created_at: str
    updated_at: str

    @classmethod
    def get_value(cls, user_id: int, tool_name: str, key: str) -> str | None:
        row = (
            cls.filter("user_id", user_id)
            .filter("tool_name", tool_name)
            .filter("config_key", key)
            .first()
        )
        return row.config_value if row is not None else None

    @classmethod
    def set(cls, user_id: int, tool_name: str, key: str, value: str) -> None:
        new_id = secrets.token_hex(8)
        with Database.transaction() as conn:
            conn.execute(
                "INSERT INTO tool_configs (id, user_id, tool_name, config_key, config_value) "
                "VALUES (?, ?, ?, ?, ?) "
                "ON CONFLICT(user_id, tool_name, config_key) DO UPDATE SET "
                "config_value = excluded.config_value, "
                "updated_at = datetime('now')",
                (new_id, user_id, tool_name, key, value),
            )

    @classmethod
    def get_encrypted(cls, user_id: int, tool_name: str, key: str) -> str | None:
        encrypted = cls.get_value(user_id, tool_name, key)
        if encrypted is None:
            return None
        try:
            raw = base64.b64decode(encrypted.encode())
            return get_vault_service().decrypt_str(raw)
        except VaultLockedError:
            raise
        except Exception as exc:
            logger.warning(
                "[ToolConfig] get_encrypted('%s', '%s', '%s') failed (returning None): %s",
                user_id, tool_name, key, exc,
            )
            return None

    @classmethod
    def set_encrypted(cls, user_id: int, tool_name: str, key: str, value: str) -> None:
        try:
            blob = get_vault_service().encrypt_str(value)
            encrypted = base64.b64encode(blob).decode()
            cls.set(user_id, tool_name, key, encrypted)
        except Exception as exc:
            logger.error(
                "[ToolConfig] set_encrypted('%s', '%s', '%s') failed: %s",
                user_id, tool_name, key, exc,
                exc_info=True,
            )
            raise

    @classmethod
    def delete_all(cls, user_id: int, tool_name: str, *, keep: tuple[str, ...] = ()) -> None:
        rows = cls.filter("user_id", user_id).filter("tool_name", tool_name)
        for key in keep:
            rows = rows.filter("config_key", key, "!=")
        with Database.transaction():
            rows.delete()
