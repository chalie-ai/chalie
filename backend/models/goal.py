# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar, Self

from configs.enums.plan_task_status import PlanTaskStatus
from models.model import Model


class Goal(Model):
    """One goal of a thread — a durable objective the agent works toward."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "thread_id", "transcript_id", "name", "description", "status", "reviewed",
        "created_at", "updated_at", "started_at", "completed_at",
    )

    @classmethod
    def get_table(cls) -> str:
        return "goals"

    thread_id: int
    transcript_id: int | None
    name: str
    description: str
    status: str
    reviewed: int
    created_at: str | None
    started_at: str | None
    completed_at: str | None
    updated_at: str | None

    @classmethod
    def for_thread(cls, thread_id: int) -> list[Self]:
        return cls.filter("thread_id", thread_id).order_by("id").get()

    @classmethod
    def unreviewed(cls, thread_id: int) -> list[Self]:
        return (
            cls.filter("thread_id", thread_id)
            .filter("reviewed", False)
            .filter("status", PlanTaskStatus.CANCELLED.value, "!=")
            .order_by("id")
            .get()
        )

    @classmethod
    def in_thread(cls, thread_id: int, goal_id: int) -> Self | None:
        return cls.filter("thread_id", thread_id).filter("id", goal_id).first()

    def set_status(self, status: PlanTaskStatus) -> None:
        self._bound_connection().execute(
            "UPDATE goals SET status = :status, reviewed = 0, updated_at = datetime('now'), "
            "started_at = CASE WHEN :started THEN coalesce(started_at, datetime('now')) ELSE started_at END, "
            "completed_at = CASE WHEN :closed THEN datetime('now') END "
            "WHERE id = :id AND status != :status",
            {
                "status": status.value,
                "started": status is PlanTaskStatus.IN_PROGRESS,
                "closed": status.closed,
                "id": self.id,
            },
        )

    def mark_reviewed(self) -> None:
        self._bound_connection().execute(
            "UPDATE goals SET reviewed = 1, updated_at = datetime('now') WHERE id = :id",
            {"id": self.id},
        )
