# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Thread — one ``threads`` row: a conversation thread, a channel's turn.

Active-record row-model. A thread is named by its ``(channel, turn_id)`` pair,
which is unique; every transcript row the thread holds points at its ``id``.
It carries what is stored once per thread: its topical label (``summary``),
the model (``provider_id``) and thinking level its turns run on, whether the
user archived it, the project (``project_id``) the person files it under, the
transcript row (``read_row_id``) it was read up to when the user last
opened it, and what the last response it kept occupied of its model's window
(``context_size``, a fraction 0..1 and None while no response has been kept
yet). A new thread starts with the model and level of its channel's
latest thread.
Holds no mp, calls no service (Rule-3 depth).
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import ClassVar, NamedTuple

from models.model import Model


class ThreadFeedState(NamedTuple):
    """What one feed row needs off a thread's row: the project it is filed
    under (None = uncategorised), whether it holds a Chalie row the person has
    not read yet, whether it is archived, and what the last response it kept
    occupied of its model's window (``context_size``, None = no reading
    yet)."""

    project_id: int | None
    unread: bool
    archived: bool
    context_size: float | None


class Thread(Model):
    """One conversation thread, keyed by its channel and turn number."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "channel", "turn_id", "summary", "provider_id", "thinking_level", "archived",
        "project_id", "read_row_id", "context_size",
    )

    @classmethod
    def get_table(cls) -> str:
        return "threads"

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
    def ensure(cls, channel: str, turn_id: int) -> int:
        """The id of the thread for ``(channel, turn_id)``, created if it has none.

        A thread it creates takes the model and thinking level of the channel's
        latest thread; the channel's first thread has no model, which means the
        default, and starts read up to nothing (``read_row_id`` 0), so its first
        answer is unread. Idempotent: a second call for the same pair — another
        writer on the same turn — returns the same id, and never restamps what
        the person has already read."""
        connection = cls._bound_connection()
        connection.execute(
            "INSERT INTO threads (channel, turn_id, provider_id, thinking_level, read_row_id) VALUES (?, ?, "
            "(SELECT provider_id FROM threads WHERE channel = ? ORDER BY turn_id DESC LIMIT 1), "
            "COALESCE((SELECT thinking_level FROM threads WHERE channel = ? ORDER BY turn_id DESC LIMIT 1), 'auto'), 0) "
            "ON CONFLICT(channel, turn_id) DO NOTHING",
            (channel, turn_id, channel, channel),
        )
        row = connection.execute(
            "SELECT id FROM threads WHERE channel = ? AND turn_id = ?",
            (channel, turn_id),
        ).fetchone()
        return int(row[0])

    @classmethod
    def of(cls, channel: str, turn_id: int) -> Thread | None:
        """The thread ``(channel, turn_id)``, or None when it has none."""
        return cls.filter("channel", channel).filter("turn_id", turn_id).first()

    @classmethod
    def latest(cls, channel: str) -> Thread | None:
        """The channel's latest thread (highest turn id), or None on a channel
        with no thread yet."""
        return cls.filter("channel", channel).order_by("turn_id DESC").first()

    @classmethod
    def set_settings(cls, channel: str, turn_id: int, provider_id: int | None, thinking_level: str) -> bool:
        """Store the model and thinking level of the thread ``(channel, turn_id)``;
        return False when there is no such thread."""
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET provider_id = ?, thinking_level = ? WHERE channel = ? AND turn_id = ?",
            (provider_id, thinking_level, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def set_archived(cls, channel: str, turn_id: int, archived: bool) -> bool:
        """Archive the thread ``(channel, turn_id)`` or bring it back; return
        False when there is no such thread."""
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET archived = ? WHERE channel = ? AND turn_id = ?",
            (int(archived), channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def idle_candidates(cls, days: int, channels: Sequence[str]) -> list[tuple[str, int]]:
        """``(channel, turn_id)`` for every unarchived thread of ``channels``
        whose newest activity is older than ``days`` days — the read half of the
        auto-archive sweep, in ONE set-based statement rather than one query per
        thread.

        A thread's newest activity is the newest ``created_at`` among its own
        transcript rows and the ``tool_calls`` rows anchored to them: a turn that
        is working, or that ran a tool, was used. The activity is folded into one
        ``activity`` CTE (one row per thread, its newest stamp) and joined to
        ``threads``, so a thread with no rows of its own has no activity to
        measure and is never a candidate — nothing here archives what it cannot
        prove is idle.

        The newest stamp is picked, and compared against ``datetime('now', ?)``,
        as TEXT, so both arms must carry one form. Transcript rows hold SQLite's
        space-separated ``datetime('now')`` form; a tool call is written with
        ``utc_now().isoformat()`` (``T`` separator, ``+00:00`` suffix), which
        sorts after the space form on the same day — so the tool-call arm is
        normalised through ``datetime(...)`` before ``MAX`` sees it.

        Only ``channels`` is filtered: the sweep is confined to the channels the
        person's thread list shows, and a ``delegate:*`` channel is never one of
        them (see :func:`~services.thread_archive_service.thread_list_channels`)."""
        if not channels:
            return []
        cutoff = f"-{int(days)} days"
        placeholders = ", ".join("?" for _ in channels)
        rows = cls._bound_connection().execute(
            "WITH activity(thread_id, last_activity) AS ("
            "  SELECT thread_id, MAX(created_at) FROM ("
            "    SELECT tr.thread_id AS thread_id, tr.created_at AS created_at"
            "    FROM transcript tr WHERE tr.thread_id IS NOT NULL"
            "    UNION ALL"
            "    SELECT tr2.thread_id, datetime(tc.created_at)"
            "    FROM tool_calls tc JOIN transcript tr2 ON tr2.id = tc.transcript_id"
            "    WHERE tr2.thread_id IS NOT NULL"
            "  ) GROUP BY thread_id"
            ") "
            "SELECT threads.channel, threads.turn_id FROM threads "
            "JOIN activity ON activity.thread_id = threads.id "
            f"WHERE threads.channel IN ({placeholders}) "
            "  AND threads.archived = 0 "
            "  AND activity.last_activity < datetime('now', ?)",
            (*channels, cutoff),
        ).fetchall()
        return [(str(row[0]), int(row[1])) for row in rows]

    @classmethod
    def set_project(cls, channel: str, turn_id: int, project_id: int | None) -> bool:
        """File the thread ``(channel, turn_id)`` under a project, or under none
        when ``project_id`` is None (uncategorised); return False when there is
        no such thread."""
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET project_id = ? WHERE channel = ? AND turn_id = ?",
            (project_id, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def set_context_size(cls, channel: str, turn_id: int, context_size: float) -> bool:
        """Stamp what the thread ``(channel, turn_id)``'s last kept response
        occupied of its model's window, as a fraction of that window. Every
        kept response overwrites the one reading the thread holds; the window
        itself is never stored. Return False when there is no such thread."""
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET context_size = ? WHERE channel = ? AND turn_id = ?",
            (context_size, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def mark_read(cls, channel: str, turn_id: int) -> bool:
        """Mark the thread ``(channel, turn_id)`` read up to its newest
        transcript row, so nothing it holds is unread any more; return False
        when there is no such thread. A thread with no rows of its own keeps 0,
        so its first answer is unread again rather than silently read."""
        cursor = cls._bound_connection().execute(
            "UPDATE threads SET read_row_id = COALESCE("
            "(SELECT MAX(id) FROM transcript WHERE channel = ? AND turn_id = ?), 0) "
            "WHERE channel = ? AND turn_id = ?",
            (channel, turn_id, channel, turn_id),
        )
        return cursor.rowcount > 0

    @classmethod
    def set_summary(cls, channel: str, turn_id: int, summary: str, *, unnamed_only: bool = False) -> bool:
        """Store (or replace) the label of the thread ``(channel, turn_id)``;
        return False when there is no such thread to carry it. ``unnamed_only``
        stores it only on a thread with no label yet — False then also when the
        thread already has one."""
        sql = "UPDATE threads SET summary = ? WHERE channel = ? AND turn_id = ?"
        if unnamed_only:
            sql += " AND summary IS NULL"
        cursor = cls._bound_connection().execute(sql, (summary, channel, turn_id))
        return cursor.rowcount > 0

    @classmethod
    def summaries(cls, channel: str, turn_ids: list[int]) -> dict[int, str]:
        """``{turn_id: summary}`` for every thread of ``turn_ids`` on ``channel``
        that has a label — the thread feed's collapsed labels."""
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
    def feed_states(cls, channel: str, turn_ids: list[int]) -> dict[int, ThreadFeedState]:
        """``{turn_id: ThreadFeedState}`` for every thread of ``turn_ids`` on
        ``channel`` — the collapsed feed's project label, unread flag and stored
        context fraction, read in ONE query for the whole page. A thread is
        unread when it holds a Chalie (``assistant``) row newer than the row the
        person last read up to; a thread whose ``read_row_id`` is NULL was
        carried forward from before the read marker exists and is never unread.
        A turn of ``turn_ids`` with no thread of its own is simply absent from
        the map."""
        if not turn_ids:
            return {}
        placeholders = ", ".join("?" for _ in turn_ids)
        rows = cls._bound_connection().execute(
            f"SELECT turn_id, project_id, "
            f"EXISTS (SELECT 1 FROM transcript tr "
            f"WHERE tr.channel = threads.channel AND tr.turn_id = threads.turn_id "
            f"AND tr.role = 'assistant' AND tr.id > threads.read_row_id), archived, context_size "
            f"FROM threads WHERE channel = ? AND turn_id IN ({placeholders})",
            (channel, *turn_ids),
        ).fetchall()
        return {
            int(row[0]): ThreadFeedState(row[1], bool(row[2]), bool(row[3]), row[4])
            for row in rows
        }
