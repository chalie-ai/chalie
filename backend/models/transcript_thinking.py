from __future__ import annotations

import json
from typing import ClassVar, NamedTuple, Self, cast

from models.model import Model


class ThinkingSummary(NamedTuple):
    """Aggregate thinking totals for one transcript row."""

    trace_count: int
    duration_ms: int
    tokens: int


class TranscriptThinking(Model):
    """One ``transcript_thinking`` row: a chain-of-thought trace anchored to
    a transcript row."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id",
        "transcript_id",
        "thinking_trace",
        "duration_ms",
        "tokens",
    )

    @classmethod
    def get_table(cls) -> str:
        return "transcript_thinking"

    transcript_id: int
    thinking_trace: str
    duration_ms: int
    tokens: int

    @classmethod
    def insert(cls, transcript_id: int, thinking_trace: str, duration_ms: int, tokens: int) -> Self:
        return cls(
            transcript_id=transcript_id,
            thinking_trace=thinking_trace,
            duration_ms=duration_ms,
            tokens=tokens,
        ).save()

    @classmethod
    def for_transcripts(cls, transcript_ids: list[int]) -> list[Self]:
        return cls._select_where_in_json("transcript_id", transcript_ids, order_by="id")

    @classmethod
    def summaries(cls, transcript_ids: list[int]) -> dict[int, ThinkingSummary]:
        if not transcript_ids:
            return {}
        cursor = cls._bound_connection().execute(
            "SELECT transcript_id, COUNT(*) AS count, SUM(duration_ms) AS duration_ms, "
            "SUM(tokens) AS tokens "
            "FROM transcript_thinking "
            "WHERE transcript_id IN (SELECT value FROM json_each(?)) "
            "GROUP BY transcript_id",
            (json.dumps(list(transcript_ids)),),
        )
        return {
            cast("int", row["transcript_id"]): ThinkingSummary(
                trace_count=row["count"],
                duration_ms=row["duration_ms"] or 0,
                tokens=row["tokens"] or 0,
            )
            for row in cursor.fetchall()
        }

    @classmethod
    def by_turn(cls, channel: str, turn_id: int) -> list[Self]:
        cursor = cls._bound_connection().execute(
            "SELECT tt.* FROM transcript_thinking tt "
            "JOIN transcript t ON tt.transcript_id = t.id "
            "WHERE t.channel = ? AND t.turn_id = ? ORDER BY tt.id",
            (channel, turn_id),
        )
        return [cls.hydrate(row) for row in cursor.fetchall()]

    @classmethod
    def by_exchange(cls, channel: str, turn_id: int, since_transcript_id: int | None = None) -> list[Self]:
        if since_transcript_id is None:
            return cls.by_turn(channel, turn_id)
        cursor = cls._bound_connection().execute(
            "SELECT tt.* FROM transcript_thinking tt "
            "JOIN transcript t ON tt.transcript_id = t.id "
            "WHERE t.channel = ? AND t.turn_id = ? AND tt.transcript_id >= ? "
            "ORDER BY tt.id",
            (channel, turn_id, since_transcript_id),
        )
        return [cls.hydrate(row) for row in cursor.fetchall()]
