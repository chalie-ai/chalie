from __future__ import annotations

from typing import ClassVar

from models.model import Model


class VoiceTranscript(Model):
    """One pipeline outcome per settled transcript row, keyed by ``transcript_id``."""

    __columns__: ClassVar[tuple[str, ...]] = ("transcript_id", "file_path")

    @classmethod
    def get_table(cls) -> str:
        return "voice_transcript"

    transcript_id: int
    file_path: str | None

    def record(self) -> None:
        self._bound_connection().execute(
            "INSERT INTO voice_transcript (transcript_id, file_path) "
            "VALUES (?, ?) "
            "ON CONFLICT(transcript_id) DO NOTHING",
            (self.transcript_id, self.file_path),
        )

    @classmethod
    def for_transcripts(cls, transcript_ids: list[int]) -> "list[VoiceTranscript]":
        return cls._select_where_in_json("transcript_id", transcript_ids)
