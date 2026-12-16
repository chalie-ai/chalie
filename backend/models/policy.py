from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from models.model import Model
from services.database import Database

if TYPE_CHECKING:
    from models.policy_blocked_log import PolicyBlockedLog


class Policy(Model):
    """One ``policy`` row, keyed by ``(user_id, channel, permission)``."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "channel", "permission", "setting",
    )

    @classmethod
    def get_table(cls) -> str:
        return "policy"

    user_id: int
    channel: str
    permission: str
    setting: str

    @classmethod
    def get_or_create_default(cls, user_id: int, channel: str, permission: str) -> str:
        with Database.transaction() as conn:
            row = conn.execute(
                "SELECT setting FROM policy WHERE user_id = ? AND channel = ? AND permission = ?",
                (user_id, channel, permission),
            ).fetchone()
            if row is not None:
                return str(row[0])
            conn.execute(
                "INSERT OR IGNORE INTO policy (user_id, channel, permission, setting) "
                "VALUES (?, ?, ?, 'ask')",
                (user_id, channel, permission),
            )
            return "ask"

    @classmethod
    def upsert(cls, user_id: int, channel: str, permission: str, setting: str) -> int:
        with Database.transaction() as conn:
            cur = conn.execute(
                "INSERT INTO policy (user_id, channel, permission, setting) VALUES (?, ?, ?, ?) "
                "ON CONFLICT(user_id, channel, permission) DO UPDATE SET setting = ?",
                (user_id, channel, permission, setting, setting),
            )
            return cur.rowcount

    @classmethod
    def insert_or_ignore(cls, user_id: int, channel: str, permission: str, setting: str) -> int:
        with Database.transaction() as conn:
            return conn.execute(
                "INSERT OR IGNORE INTO policy (user_id, channel, permission, setting) "
                "VALUES (?, ?, ?, ?)",
                (user_id, channel, permission, setting),
            ).rowcount

    @classmethod
    def clear_all(cls, user_id: int) -> int:
        with Database.transaction() as conn:
            return conn.execute("DELETE FROM policy WHERE user_id = ?", (user_id,)).rowcount

    @classmethod
    def delete_unseeded(cls, user_id: int, permissions: set[str]) -> int:
        if not permissions:
            return 0
        placeholders = ", ".join("?" for _ in permissions)
        with Database.transaction() as conn:
            return conn.execute(
                f"DELETE FROM policy WHERE user_id = ? AND permission NOT IN ({placeholders}) "
                "AND substr(permission, 1, 5) != '_mcp_'",
                (user_id, *permissions),
            ).rowcount

    def get_blocked_entry(self) -> list[PolicyBlockedLog]:
        from models.policy_blocked_log import PolicyBlockedLog  # noqa: PLC0415
        return (
            PolicyBlockedLog.filter("action_id", self.permission)
            .filter("context", self.channel)
            .filter("user_id", self.user_id)
            .order_by("created_at DESC")
            .get()
        )
