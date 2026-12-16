from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from models.model import Model
from services.database import Database

if TYPE_CHECKING:
    from models.policy import Policy


class PolicyBlockedLog(Model):
    """One ``policy_blocked_log`` row: a blocked action record."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "action_id", "context", "reason", "params_json", "created_at",
    )

    @classmethod
    def get_table(cls) -> str:
        return "policy_blocked_log"

    user_id: int
    action_id: str
    context: str
    reason: str
    params_json: str | None
    created_at: str

    @classmethod
    def log_blocked(cls, user_id: int, action_id: str, context: str, reason: str, created_at: str) -> None:
        with Database.transaction():
            cls(
                user_id=user_id,
                action_id=action_id,
                context=context,
                reason=reason,
                created_at=created_at,
            ).save()

    @classmethod
    def clear_all(cls, user_id: int) -> int:
        with Database.transaction() as conn:
            return conn.execute(
                "DELETE FROM policy_blocked_log WHERE user_id = ?", (user_id,)
            ).rowcount

    def policy(self) -> Policy | None:
        from models.policy import Policy  # noqa: PLC0415
        return (
            Policy.filter("permission", self.action_id)
            .filter("channel", self.context)
            .filter("user_id", self.user_id)
            .first()
        )
