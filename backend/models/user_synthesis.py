from __future__ import annotations

from models.model import Model


class UserSynthesisRow(Model):
    """One ``user_synthesis`` row: an immutable versioned snapshot of the user profile."""

    __columns__ = ("id", "user_id", "version", "content", "created_at")

    @classmethod
    def get_table(cls) -> str:
        return "user_synthesis"

    user_id: int
    version: int
    content: str
    created_at: str

    @classmethod
    def latest(cls, user_id: int) -> "UserSynthesisRow | None":
        return cls.filter("user_id", user_id).order_by("id DESC").first()

    @classmethod
    def latest_content(cls, user_id: int) -> str:
        row = cls.latest(user_id)
        return row.content if row is not None else ""

    @classmethod
    def write(cls, user_id: int, content: str) -> None:
        cls._bound_connection().execute(
            "INSERT INTO user_synthesis (user_id, version, content) "
            "SELECT ?, COALESCE(MAX(version), 0) + 1, ? "
            "FROM user_synthesis WHERE user_id = ?",
            (user_id, content, user_id),
        )