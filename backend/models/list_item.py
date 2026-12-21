from __future__ import annotations

import secrets
from typing import ClassVar, Self

from models.model import Model

_OWNED_LIST = "list_id IN (SELECT id FROM lists WHERE user_id = ?)"


class ListItem(Model):
    """One ``list_items`` row: field storage + user-scoped CRUD + the
    position/dedupe reads and content-addressed targeted writes."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "list_id", "content", "checked", "position", "metadata",
        "added_at", "updated_at", "removed_at",
    )

    @classmethod
    def get_table(cls) -> str:
        return "list_items"

    list_id: str
    content: str
    checked: int
    position: int
    metadata: str
    added_at: str
    updated_at: str
    removed_at: str | None

    def save(self) -> Self:
        if self.id is not None:
            return super().save()
        self.id = secrets.token_hex(4)
        connection = self._bound_connection()
        columns = self._fields()
        values = [getattr(self, name) for name in columns]
        column_list = ", ".join(columns)
        placeholders = ", ".join("?" for _ in columns)
        connection.execute(
            f"INSERT INTO {self.get_table()} ({column_list}) VALUES ({placeholders})",
            values,
        )
        return self

    @classmethod
    def active(cls, list_id: str, user_id: int) -> list[Self]:
        rows = cls._bound_connection().execute(
            "SELECT * FROM list_items "
            f"WHERE list_id = ? AND removed_at IS NULL AND {_OWNED_LIST} "
            "ORDER BY position ASC, added_at ASC",
            (list_id, user_id),
        ).fetchall()
        return [cls.hydrate(row) for row in rows]

    @classmethod
    def by_id_in_list(cls, item_id: str, list_id: str, user_id: int) -> Self | None:
        row = cls._bound_connection().execute(
            "SELECT * FROM list_items "
            f"WHERE id = ? AND list_id = ? AND removed_at IS NULL AND {_OWNED_LIST} LIMIT 1",
            (item_id, list_id, user_id),
        ).fetchone()
        return cls.hydrate(row) if row is not None else None

    @classmethod
    def max_position(cls, list_id: str, user_id: int) -> int:
        row = cls._bound_connection().execute(
            "SELECT COALESCE(MAX(position), -1) FROM list_items "
            f"WHERE list_id = ? AND removed_at IS NULL AND {_OWNED_LIST}",
            (list_id, user_id),
        ).fetchone()
        return int(row[0]) if row is not None else -1

    @classmethod
    def active_normalized_contents(cls, list_id: str, user_id: int) -> set[str]:
        rows = cls._bound_connection().execute(
            "SELECT LOWER(TRIM(content)) FROM list_items "
            f"WHERE list_id = ? AND removed_at IS NULL AND {_OWNED_LIST}",
            (list_id, user_id),
        ).fetchall()
        return {str(row[0]) for row in rows}

    @classmethod
    def find_removed_by_content(cls, list_id: str, normalized_content: str, user_id: int) -> str | None:
        row = cls._bound_connection().execute(
            "SELECT id FROM list_items "
            "WHERE list_id = ? AND LOWER(TRIM(content)) = ? AND removed_at IS NOT NULL "
            f"AND {_OWNED_LIST} "
            "ORDER BY removed_at DESC LIMIT 1",
            (list_id, normalized_content, user_id),
        ).fetchone()
        return str(row[0]) if row is not None else None

    @classmethod
    def revive(cls, item_id: str, position: int, user_id: int) -> None:
        cls._bound_connection().execute(
            "UPDATE list_items SET removed_at = NULL, checked = 0, "
            "position = ?, updated_at = datetime('now') "
            f"WHERE id = ? AND {_OWNED_LIST}",
            (position, item_id, user_id),
        )

    @classmethod
    def clear_active(cls, list_id: str, user_id: int) -> int:
        cursor = cls._bound_connection().execute(
            "UPDATE list_items SET removed_at = datetime('now'), updated_at = datetime('now') "
            f"WHERE list_id = ? AND removed_at IS NULL AND {_OWNED_LIST}",
            (list_id, user_id),
        )
        return cursor.rowcount or 0

    @classmethod
    def remove_by_content(cls, list_id: str, normalized_content: str, user_id: int) -> int:
        cursor = cls._bound_connection().execute(
            "UPDATE list_items SET removed_at = datetime('now'), updated_at = datetime('now') "
            "WHERE list_id = ? AND LOWER(TRIM(content)) = ? AND removed_at IS NULL "
            f"AND {_OWNED_LIST}",
            (list_id, normalized_content, user_id),
        )
        return cursor.rowcount or 0

    @classmethod
    def set_checked_by_content(cls, list_id: str, normalized_content: str, checked: bool, user_id: int) -> int:
        cursor = cls._bound_connection().execute(
            "UPDATE list_items SET checked = ?, updated_at = datetime('now') "
            "WHERE list_id = ? AND LOWER(TRIM(content)) = ? AND removed_at IS NULL "
            f"AND {_OWNED_LIST}",
            (1 if checked else 0, list_id, normalized_content, user_id),
        )
        return cursor.rowcount or 0

    @classmethod
    def update_fields(cls, item_id: str, list_id: str, fields: dict[str, object], user_id: int) -> int:
        set_clauses = [f"{key} = ?" for key in fields]
        set_clauses.append("updated_at = datetime('now')")
        values: list[object] = list(fields.values())
        values.extend([item_id, list_id, user_id])
        cursor = cls._bound_connection().execute(
            f"UPDATE list_items SET {', '.join(set_clauses)} "
            "WHERE id = ? AND list_id = ? AND removed_at IS NULL "
            f"AND {_OWNED_LIST}",
            values,
        )
        return cursor.rowcount or 0

    @classmethod
    def soft_remove(cls, item_id: str, list_id: str, user_id: int) -> int:
        cursor = cls._bound_connection().execute(
            "UPDATE list_items SET removed_at = datetime('now'), updated_at = datetime('now') "
            "WHERE id = ? AND list_id = ? AND removed_at IS NULL "
            f"AND {_OWNED_LIST}",
            (item_id, list_id, user_id),
        )
        return cursor.rowcount or 0