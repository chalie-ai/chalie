from __future__ import annotations

import json
from collections.abc import Sequence
from typing import ClassVar, Self

from models.model import Model


class ToolCall(Model):
    """One ``tool_calls`` row: field storage + CRUD + live-frame projection."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id",
        "transcript_id",
        "tool_name",
        "params",
        "result",
        "summary",
        "created_at",
        "ended_at",
        "state",
        "card",
        "video",
    )

    @classmethod
    def get_table(cls) -> str:
        return "tool_calls"

    STARTED: ClassVar[str] = "started"
    DONE: ClassVar[str] = "done"
    ERROR: ClassVar[str] = "error"

    transcript_id: int
    tool_name: str
    params: str
    result: str
    summary: str
    created_at: str
    ended_at: str | None
    state: str
    card: str | None = None
    video: int = 0

    type: str
    turn_id: int
    delegate: dict[str, object] | None = None

    def to_json(self) -> str:
        return json.dumps(
            {
                "id": self.id,
                "tool_name": self.tool_name,
                "params": json.loads(self.params),
                "summary": self.summary,
                "created_at": self.created_at,
                "ended_at": self.ended_at,
                "state": self.state,
                "delegate": self.delegate,
                "video": bool(self.video),
            },
            default=self._json_default,
        )

    @classmethod
    def by_turn(cls, channel: str, turn_id: int) -> list[Self]:
        cursor = cls._bound_connection().execute(
            "SELECT tc.* FROM tool_calls tc "
            "JOIN transcript t ON tc.transcript_id = t.id "
            "WHERE t.channel = ? AND t.turn_id = ? ORDER BY tc.id",
            (channel, turn_id),
        )
        return [cls.hydrate(row) for row in cursor.fetchall()]

    @classmethod
    def by_exchange(cls, channel: str, turn_id: int, since_transcript_id: int) -> list[Self]:
        cursor = cls._bound_connection().execute(
            "SELECT tc.* FROM tool_calls tc "
            "JOIN transcript t ON tc.transcript_id = t.id "
            "WHERE t.channel = ? AND t.turn_id = ? AND tc.transcript_id >= ? "
            "ORDER BY tc.id",
            (channel, turn_id, since_transcript_id),
        )
        return [cls.hydrate(row) for row in cursor.fetchall()]

    @classmethod
    def owned(cls, call_id: int, user_id: int) -> bool:
        row = cls._bound_connection().execute(
            "SELECT 1 FROM tool_calls tc JOIN transcript t ON tc.transcript_id = t.id "
            "JOIN threads th ON t.thread_id = th.id WHERE tc.id = ? AND th.user_id = ?",
            (call_id, user_id),
        ).fetchone()
        return row is not None

    @classmethod
    def by_transcript(cls, transcript_id: int) -> list[Self]:
        return cls.filter("transcript_id", transcript_id).order_by("id").get()

    @classmethod
    def chips(cls, transcript_ids: list[int], fields: Sequence[str]) -> list[dict[str, object]]:
        picked = ", ".join("?, json_extract(params, ?)" for _ in fields)
        marks = ", ".join("?" for _ in transcript_ids)
        cursor = cls._bound_connection().execute(
            "SELECT id, transcript_id, tool_name, COALESCE(summary, '') AS summary, state, created_at, ended_at, "
            "card, video, "
            f"json_patch('{{}}', json_object({picked})) AS params "
            f"FROM tool_calls WHERE transcript_id IN ({marks}) ORDER BY id",
            [*(arg for field in fields for arg in (field, f'$."{field}"')), *transcript_ids],
        )
        return [dict(row) for row in cursor.fetchall()]

    @classmethod
    def rich_calls(cls, transcript_ids: Sequence[int], tags: Sequence[str]) -> dict[str, tuple[int, str]]:
        marks = ", ".join("?" for _ in transcript_ids)
        trailer = "substr(result, instr(result, char(10) || char(10)))"
        found: dict[str, tuple[int, str]] = {}
        for tag in tags:
            row = cls._bound_connection().execute(
                f"SELECT id, created_at FROM tool_calls WHERE transcript_id IN ({marks}) AND tool_name = ? "
                f"AND instr(result, char(10) || char(10)) > 0 "
                f"AND (instr({trailer}, ?) > 0 OR instr({trailer}, ?) > 0) ORDER BY id LIMIT 1",
                [*transcript_ids, tag.rsplit("_", 1)[0], f"<span id='{tag}'>", f'<span id="{tag}">'],
            ).fetchone()
            if row is not None:
                found[tag] = (int(row[0]), str(row[1]))
        return found

    @classmethod
    def usage_counts(cls, user_id: int, exclude: Sequence[str] = ()) -> list[dict[str, object]]:
        clauses = ["th.user_id = ?"]
        params: list[object] = [user_id]
        if exclude:
            placeholders = ",".join("?" for _ in exclude)
            clauses.append(f"tc.tool_name NOT IN ({placeholders})")
            params.extend(exclude)
        cursor = cls._bound_connection().execute(
            "SELECT tc.tool_name, COUNT(*) AS count, MAX(tc.created_at) AS last_used_at "
            f"FROM {cls.get_table()} tc "
            "JOIN transcript t ON tc.transcript_id = t.id "
            "JOIN threads th ON t.thread_id = th.id "
            f"WHERE {' AND '.join(clauses)} "
            "GROUP BY tc.tool_name "
            "ORDER BY last_used_at DESC",
            params,
        )
        return [dict(row) for row in cursor.fetchall()]

    @classmethod
    def in_window(cls, lo: str, hi: str, user_id: int) -> list[dict[str, object]]:
        rows = cls._bound_connection().execute(
            "SELECT tool_name, params, result, created_at FROM tool_calls "
            "WHERE created_at >= ? AND created_at <= ? AND tool_name != ? "
            "AND transcript_id IN (SELECT id FROM transcript "
            "WHERE thread_id IN (SELECT id FROM threads WHERE user_id = ?)) "
            "ORDER BY created_at ASC, id ASC",
            (lo, hi, "narration", user_id),
        ).fetchall()
        return [dict(row) for row in rows]
