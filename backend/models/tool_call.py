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
    def by_transcript(cls, transcript_id: int) -> list[Self]:
        return cls.filter("transcript_id", transcript_id).order_by("id").get()

    @classmethod
    def by_transcripts(cls, transcript_ids: list[int]) -> list[Self]:
        return cls.filter_in("transcript_id", transcript_ids).order_by("id").get()

    @classmethod
    def usage_counts(cls, exclude: Sequence[str] = ()) -> list[dict[str, object]]:
        clause = ""
        params: tuple[str, ...] = ()
        if exclude:
            placeholders = ",".join("?" for _ in exclude)
            clause = f"WHERE tool_name NOT IN ({placeholders}) "
            params = tuple(exclude)
        cursor = cls._bound_connection().execute(
            "SELECT tool_name, COUNT(*) AS count, MAX(created_at) AS last_used_at "
            f"FROM {cls.get_table()} {clause}"
            "GROUP BY tool_name "
            "ORDER BY last_used_at DESC",
            params,
        )
        return [dict(row) for row in cursor.fetchall()]
