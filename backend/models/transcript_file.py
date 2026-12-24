from __future__ import annotations

from typing import ClassVar

from models.model import Model


class TranscriptFile(Model):
    """One transcript↔file link, keyed by the composite ``(transcript_id, path)``."""

    __columns__: ClassVar[tuple[str, ...]] = ("transcript_id", "path")

    @classmethod
    def get_table(cls) -> str:
        return "transcript_files"

    transcript_id: int
    path: str

    @classmethod
    def links_by_transcript(cls, transcript_ids: list[int]) -> dict[int, list[str]]:
        by_id: dict[int, list[str]] = {}
        for link in cls.filter_in("transcript_id", transcript_ids).order_by("rowid").get():
            by_id.setdefault(link.transcript_id, []).append(link.path)
        return by_id

    def link(self) -> None:
        self._bound_connection().execute(
            "INSERT INTO transcript_files (transcript_id, path) "
            "VALUES (?, ?) "
            "ON CONFLICT(transcript_id, path) DO NOTHING",
            (self.transcript_id, self.path),
        )
