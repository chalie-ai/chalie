from __future__ import annotations

import sqlite3
from typing import ClassVar, cast

from models.model import Model
from models.thread import Thread
from services._vec_upsert import vec0_upsert
from services.database import Database


class ScheduledItem(Model):
    """One ``scheduled_items`` row: a prompt-only, dumb-cron reminder/recurring-prompt."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "message", "start_at",
        "cron_minute", "cron_hour", "cron_dom", "cron_month", "cron_dow",
        "enabled", "channel", "created_by_session", "created_at",
    )

    SCHEDULE_CHANNEL: ClassVar[str] = "schedule"

    @classmethod
    def get_table(cls) -> str:
        return "scheduled_items"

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
        cls, columns: tuple[str, ...], *, limit: int | None = None
    ) -> list[dict[str, object]]:
        query = cls.order_by("start_at")
        if limit is not None:
            query = query.limit(limit)
        return query.select(*columns)

    @classmethod
    def recent(
        cls, *, limit: int | None = None, offset: int = 0
    ) -> list[ScheduledItem]:
        query = cls.order_by("created_at DESC")
        if limit is not None:
            query = query.limit(limit).offset(offset)
        return query.get()

    @classmethod
    def search_by_message(cls, pattern: str) -> list[dict[str, object]]:
        return (
            cls.filter("message", pattern, "LIKE")
            .order_by("created_at")
            .select("id", "message")
        )

    @classmethod
    def due_at(cls, now_iso: str) -> list[dict[str, object]]:
        return (
            cls.filter("enabled", 1)
            .filter("start_at", now_iso, "<=")
            .select(
                "id", "message",
                "cron_minute", "cron_hour", "cron_dom", "cron_month", "cron_dow",
            )
        )

    @classmethod
    def vector_search(cls, embedding_blob: bytes, limit: int) -> list[sqlite3.Row]:
        cursor = cls._bound_connection().execute(
            """
            SELECT s.id, s.message, s.start_at,
                   s.cron_minute, s.cron_hour, s.cron_dom, s.cron_month, s.cron_dow,
                   v.distance
            FROM scheduled_items_vec v
            JOIN scheduled_items s ON s.rowid = v.rowid
            WHERE v.embedding MATCH ?
              AND k = ?
            ORDER BY v.distance
            """,
            (embedding_blob, limit),
        )
        return cursor.fetchall()

    @classmethod
    def create(cls, **fields: object) -> ScheduledItem:
        item = cls(**fields)
        with Database.transaction():
            item.save()
            Thread.ensure(cls.SCHEDULE_CHANNEL, cast(int, item.id))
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
