from __future__ import annotations

import secrets
import sqlite3
from typing import ClassVar, Self

from models.model import Model


class List(Model):
    """One ``lists`` row: field storage + user-scoped CRUD + the name-collision
    lookup, counted-summary read, targeted updates."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "name", "list_type", "metadata", "created_at", "updated_at", "deleted_at",
    )

    @classmethod
    def get_table(cls) -> str:
        return "lists"

    user_id: int
    name: str
    list_type: str
    metadata: str
    created_at: str
    updated_at: str
    deleted_at: str | None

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
    def by_id(cls, user_id: int, list_id: str) -> Self | None:
        return (
            cls.filter("user_id", user_id)
            .filter("id", list_id)
            .filter("deleted_at", None, "IS")
            .first()
        )

    @classmethod
    def find_by_name(cls, user_id: int, name: str) -> Self | None:
        row = cls._bound_connection().execute(
            "SELECT * FROM lists WHERE user_id = ? AND LOWER(name) = LOWER(?) "
            "AND deleted_at IS NULL LIMIT 1",
            (user_id, name),
        ).fetchone()
        return cls.hydrate(row) if row is not None else None

    @classmethod
    def with_counts(cls, user_id: int) -> list[sqlite3.Row]:
        cursor = cls._bound_connection().execute(
            "SELECT "
            "    l.id, l.name, l.list_type, l.created_at, l.updated_at, "
            "    SUM(CASE WHEN li.removed_at IS NULL AND li.id IS NOT NULL THEN 1 ELSE 0 END) AS item_count, "
            "    SUM(CASE WHEN li.removed_at IS NULL AND li.checked THEN 1 ELSE 0 END) AS checked_count "
            "FROM lists l "
            "LEFT JOIN list_items li ON li.list_id = l.id "
            "WHERE l.deleted_at IS NULL AND l.user_id = ? "
            "GROUP BY l.id, l.name, l.list_type, l.created_at, l.updated_at "
            "ORDER BY l.updated_at DESC",
            (user_id,),
        )
        return cursor.fetchall()

    @classmethod
    def update_fields(cls, user_id: int, list_id: str, fields: dict[str, object]) -> int:
        set_clauses = [f"{key} = ?" for key in fields]
        set_clauses.append("updated_at = datetime('now')")
        values: list[object] = list(fields.values())
        values.extend([list_id, user_id])
        cursor = cls._bound_connection().execute(
            f"UPDATE lists SET {', '.join(set_clauses)} "
            "WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
            values,
        )
        return cursor.rowcount or 0

    @classmethod
    def soft_delete(cls, user_id: int, list_id: str) -> int:
        cursor = cls._bound_connection().execute(
            "UPDATE lists SET deleted_at = datetime('now'), updated_at = datetime('now') "
            "WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
            (list_id, user_id),
        )
        return cursor.rowcount or 0

    @classmethod
    def touch(cls, user_id: int, list_id: str) -> None:
        cls._bound_connection().execute(
            "UPDATE lists SET updated_at = datetime('now') WHERE id = ? AND user_id = ?",
            (list_id, user_id),
        )
