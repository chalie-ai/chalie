from __future__ import annotations

import sqlite3
from typing import ClassVar, Self, cast

from models.model import Model
from models.thread import Thread
from services._vec_upsert import vec0_upsert
from services.database import Database


class ScheduledItem(Model):
    """One ``scheduled_items`` row: field storage + user-scoped CRUD, reads,
    the vec0 search, and the paired embedding delete."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "message", "start_at",
        "cron_minute", "cron_hour", "cron_dom", "cron_month", "cron_dow",
        "enabled", "channel", "created_by_session", "created_at",
    )

    SCHEDULE_CHANNEL: ClassVar[str] = "schedule"

    @classmethod
    def get_table(cls) -> str:
        return "scheduled_items"

    user_id: int
    message: str
    start_at: str
    cron_minute: str
    cron_hour: str
    cron_dom: str
    cron_month: str
    cron_dow: str
    enabled: int
    channel: str | None
    created_by_session: str | None
    created_at: str

    @classmethod
    def by_start_at(
        cls, user_id: int, columns: tuple[str, ...], *, limit: int | None = None
    ) -> list[dict[str, object]]:
        query = cls.filter("user_id", user_id).order_by("start_at")
        if limit is not None:
            query = query.limit(limit)
        return query.select(*columns)

    @classmethod
    def recent(
        cls, user_id: int, *, limit: int | None = None, offset: int = 0
    ) -> list[Self]:
        query = cls.filter("user_id", user_id).order_by("created_at DESC")
        if limit is not None:
            query = query.limit(limit).offset(offset)
        return query.get()

    @classmethod
    def search_by_message(cls, user_id: int, pattern: str) -> list[dict[str, object]]:
        return (
            cls.filter("user_id", user_id)
            .filter("message", pattern, "LIKE")
            .order_by("created_at")
            .select("id", "message")
        )

    @classmethod
    def due_at(cls, now_iso: str) -> list[dict[str, object]]:
        return (
            cls.filter("enabled", 1)
            .filter("start_at", now_iso, "<=")
            .select(
                "id", "user_id", "message",
                "cron_minute", "cron_hour", "cron_dom", "cron_month", "cron_dow",
            )
        )

    @classmethod
    def vector_search(cls, user_id: int, embedding_blob: bytes, limit: int) -> list[sqlite3.Row]:
        cursor = cls._bound_connection().execute(
            """
            SELECT s.id, s.message, s.start_at,
                   s.cron_minute, s.cron_hour, s.cron_dom, s.cron_month, s.cron_dow,
                   v.distance
            FROM scheduled_items_vec v
            JOIN scheduled_items s ON s.rowid = v.rowid
            WHERE v.embedding MATCH ?
              AND s.user_id = ?
              AND k = ?
            ORDER BY v.distance
            """,
            (embedding_blob, user_id, limit),
        )
        return cursor.fetchall()

    @classmethod
    def owned(cls, item_id: int, user_id: int) -> Self | None:
        return cls.filter("id", item_id).filter("user_id", user_id).first()

    @classmethod
    def create(cls, user_id: int, **fields: object) -> Self:
        item = cls(user_id=user_id, **fields)
        with Database.transaction():
            item.save()
            Thread.ensure(cls.SCHEDULE_CHANNEL, cast(int, item.id), user_id)
        return item

    @classmethod
    def write_embedding(cls, item_id: int, embedding_blob: bytes) -> None:
        with Database.transaction() as conn:
            if conn.execute(
                "SELECT 1 FROM scheduled_items WHERE id = ?", (item_id,)
            ).fetchone() is None:
                return
            vec0_upsert(conn, "scheduled_items_vec", item_id, embedding_blob)

    @classmethod
    def delete_embedding(cls, item_id: int) -> None:
        cls._bound_connection().execute(
            "DELETE FROM scheduled_items_vec WHERE rowid = ?", (item_id,)
        )
