# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from collections.abc import Sequence
from datetime import timedelta
from typing import ClassVar, NamedTuple

from configs.enums.channels import Channel
from models.model import Model


class ThreadFeedState(NamedTuple):
    """What one thread feed row needs off a thread's row: its project, whether
    it is archived or unread, and its stored context fraction."""

    project_id: int | None
    unread: bool
    archived: bool
    context_size: float | None


class Thread(Model):
    """One conversation thread, keyed by its channel and turn number."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "channel", "turn_id", "summary", "provider_id", "thinking_level", "archived",
        "project_id", "read_row_id", "context_size",
    )

    @classmethod
    def get_table(cls) -> str:
        return "threads"

    user_id: int
    channel: str
    turn_id: int
    summary: str | None
    provider_id: int | None
    thinking_level: str
    archived: int
    project_id: int | None
    read_row_id: int | None
    context_size: float | None

    @classmethod
    def ensure(cls, channel: str, turn_id: int, user_id: int) -> int:
        connection = cls._bound_connection()
        connection.execute(
            "INSERT INTO threads (user_id, channel, turn_id, provider_id, thinking_level, read_row_id) "
            "VALUES (?, ?, ?, "
            "(SELECT provider_id FROM threads WHERE channel = ? AND user_id = ? ORDER BY turn_id DESC LIMIT 1), "
            "'medium', 0) "
            "ON CONFLICT(channel, turn_id) DO NOTHING",
            (user_id, channel, turn_id, channel, user_id),
        )
        row = connection.execute(
            "SELECT id FROM threads WHERE channel = ? AND turn_id = ?",
            (channel, turn_id),
        ).fetchone()
        return int(row[0])

    @classmethod
    def of(cls, channel: str, turn_id: int) -> Thread | None:
        return cls.filter("channel", channel).filter("turn_id", turn_id).first()

    @classmethod
    def chat(cls, channel: str, turn_id: int) -> Thread | None:
        return cls.of(channel, turn_id) if channel == Channel.USER else None

    @classmethod
    def owned(cls, channel: str, turn_id: int, user_id: int) -> Thread | None:
        return (
            cls.filter("channel", channel)
            .filter("turn_id", turn_id)
            .filter("user_id", user_id)
            .first()
        )

    @classmethod
    def latest(cls, channel: str) -> Thread | None:
        return cls.filter("channel", channel).order_by("turn_id DESC").first()

    @classmethod
    def set_settings(cls, channel: str, turn_id: int, provider_id: int | None, thinking_level: str) -> bool:
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET provider_id = ?, thinking_level = ? WHERE channel = ? AND turn_id = ?",
            (provider_id, thinking_level, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def set_archived(cls, channel: str, turn_id: int, archived: bool) -> bool:
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET archived = ? WHERE channel = ? AND turn_id = ?",
            (int(archived), channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def idle_candidates(
        cls, idle_for: timedelta, channels: Sequence[str], *, context_above: float | None = None
    ) -> list[tuple[str, int, int]]:
        if not channels:
            return []
        cutoff = f"-{int(idle_for.total_seconds())} seconds"
        placeholders = ", ".join("?" for _ in channels)
        rows = cls._bound_connection().execute(
            "WITH candidates AS ("
            "  SELECT id, user_id, channel, turn_id FROM threads"
            f"  WHERE channel IN ({placeholders}) AND archived = 0"
            "  AND (? IS NULL OR context_size > ?)"
            "), activity(thread_id, last_activity) AS ("
            "  SELECT thread_id, MAX(created_at) FROM ("
            "    SELECT tr.thread_id AS thread_id, tr.created_at AS created_at"
            "    FROM transcript tr WHERE tr.thread_id IN (SELECT id FROM candidates)"
            "    UNION ALL"
            "    SELECT tr2.thread_id, datetime(tc.created_at)"
            "    FROM tool_calls tc JOIN transcript tr2 ON tr2.id = tc.transcript_id"
            "    WHERE tr2.thread_id IN (SELECT id FROM candidates)"
            "  ) GROUP BY thread_id"
            ") "
            "SELECT candidates.channel, candidates.turn_id, candidates.user_id FROM candidates "
            "JOIN activity ON activity.thread_id = candidates.id "
            "WHERE activity.last_activity < datetime('now', ?)",
            (*channels, context_above, context_above, cutoff),
        ).fetchall()
        return [(str(row[0]), int(row[1]), int(row[2])) for row in rows]

    @classmethod
    def set_project(cls, channel: str, turn_id: int, project_id: int | None) -> bool:
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET project_id = ? WHERE channel = ? AND turn_id = ?",
            (project_id, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def set_context_size(cls, channel: str, turn_id: int, context_size: float) -> bool:
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET context_size = ? WHERE channel = ? AND turn_id = ?",
            (context_size, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def clear_context_size(cls, channel: str, turn_id: int, reading: float) -> bool:
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET context_size = NULL WHERE channel = ? AND turn_id = ? AND context_size = ?",
            (channel, turn_id, reading),
        )
        return cursor.rowcount > 0

    @classmethod
    def mark_read(cls, channel: str, turn_id: int) -> bool:
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET read_row_id = COALESCE("
            "(SELECT MAX(id) FROM transcript WHERE channel = ? AND turn_id = ?), 0) "
            "WHERE channel = ? AND turn_id = ?",
            (channel, turn_id, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def set_summary(cls, channel: str, turn_id: int, summary: str, *, unnamed_only: bool = False) -> bool:
        sql = "UPDATE threads SET summary = ? WHERE channel = ? AND turn_id = ?"
        if unnamed_only:
            sql += " AND summary IS NULL"
        cursor = cls._bound_connection().execute(sql, (summary, channel, turn_id))
        return cursor.rowcount > 0

    @classmethod
    def summaries(cls, channel: str, turn_ids: list[int]) -> dict[int, str]:
        if not turn_ids:
            return {}
        placeholders = ", ".join("?" for _ in turn_ids)
        rows = cls._bound_connection().execute(
            f"SELECT turn_id, summary FROM threads WHERE channel = ? AND turn_id IN ({placeholders}) "
            "AND summary IS NOT NULL",
            (channel, *turn_ids),
        ).fetchall()
        return {int(row[0]): str(row[1]) for row in rows}

    @classmethod
    def feed_states(cls, channel: str, turn_ids: list[int], user_id: int) -> dict[int, ThreadFeedState]:
        if not turn_ids:
            return {}
        placeholders = ", ".join("?" for _ in turn_ids)
        rows = cls._bound_connection().execute(
            f"SELECT turn_id, project_id, "
            f"EXISTS (SELECT 1 FROM transcript tr "
            f"WHERE tr.channel = threads.channel AND tr.turn_id = threads.turn_id "
            f"AND tr.role = 'assistant' AND tr.id > threads.read_row_id), archived, context_size "
            f"FROM threads WHERE channel = ? AND user_id = ? AND turn_id IN ({placeholders})",
            (channel, user_id, *turn_ids),
        ).fetchall()
        return {
            int(row[0]): ThreadFeedState(row[1], bool(row[2]), bool(row[3]), row[4])
            for row in rows
        }
