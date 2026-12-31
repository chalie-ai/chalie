from __future__ import annotations

from typing import ClassVar, Self

from configs.enums.plan_task_status import PlanTaskStatus
from models.model import Model


PLAN_NUDGE = (
    "Your session was interrupted, continue where you left off. "
    "If there is nothing left to do mark every open task in your plan as done or cancelled"
)


class PlanTask(Model):
    """One task of the plan the agent keeps while it works one message."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "transcript_id", "position", "title", "task", "status",
    )

    @classmethod
    def get_table(cls) -> str:
        return "plan_tasks"

    transcript_id: int
    position: int
    title: str
    task: str
    status: str

    @property
    def closed(self) -> bool:
        return PlanTaskStatus(self.status).closed

    @classmethod
    def for_transcript(cls, transcript_id: int) -> list[Self]:
        return cls.filter("transcript_id", transcript_id).order_by("position").get()

    @classmethod
    def for_transcripts(cls, transcript_ids: list[int]) -> list[Self]:
        return cls._select_where_in_json("transcript_id", transcript_ids, order_by="id")

    @classmethod
    def next_position(cls, transcript_id: int) -> int:
        row = cls._bound_connection().execute(
            "SELECT COALESCE(MAX(position), 0) + 1 FROM plan_tasks WHERE transcript_id = ?",
            (transcript_id,),
        ).fetchone()
        return int(row[0]) if row is not None else 1

    @classmethod
    def at(cls, transcript_id: int, position: int) -> Self | None:
        return cls.filter("transcript_id", transcript_id).filter("position", position).first()
