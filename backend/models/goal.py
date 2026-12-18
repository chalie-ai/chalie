# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar, Self, cast

from configs.enums.channels import Channel
from configs.enums.plan_task_status import PlanTaskStatus
from models.model import Model
from models.thread import Thread

NOT_A_CHAT_THREAD = "Goals belong to chat threads; this turn is not on one."


def chat_thread(channel: str, turn_id: int) -> Thread | None:
    if channel != Channel.USER:
        return None
    return Thread.of(channel, turn_id)


class Goal(Model):
    """One goal of a thread — a durable objective the agent works toward."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "goal_id", "thread_id", "name", "description", "status",
        "created_at", "updated_at", "started_at", "completed_at",
    )

    @classmethod
    def get_table(cls) -> str:
        return "goals"

    goal_id: int
    thread_id: int
    name: str
    description: str
    status: str
    created_at: str | None
    started_at: str | None
    completed_at: str | None
    updated_at: str | None

    @classmethod
    def for_thread(cls, thread_id: int) -> list[Self]:
        return cls.filter("thread_id", thread_id).order_by("goal_id").get()

    @classmethod
    def open_for_thread(cls, thread_id: int) -> list[Self]:
        return (
            cls.filter("thread_id", thread_id)
            .filter("status", PlanTaskStatus.DONE.value, "!=")
            .filter("status", PlanTaskStatus.CANCELLED.value, "!=")
            .order_by("goal_id")
            .get()
        )

    @classmethod
    def in_thread(cls, thread_id: int, goal_id: int) -> Self | None:
        return cls.filter("thread_id", thread_id).filter("goal_id", goal_id).first()

    def insert(self) -> Self:
        self.status = PlanTaskStatus.TODO.value
        cursor = self._bound_connection().execute(
            "INSERT INTO goals (thread_id, name, description, status) VALUES (?, ?, ?, ?)",
            (self.thread_id, self.name, self.description, self.status),
        )
        self.goal_id = cast("int", cursor.lastrowid)
        row = self._bound_connection().execute(
            "SELECT created_at, updated_at FROM goals WHERE goal_id = ?",
            (self.goal_id,),
        ).fetchone()
        self.created_at = row[0] if row is not None else None
        self.updated_at = row[1] if row is not None else None
        self.started_at = None
        self.completed_at = None
        return self

    def set_status(self, status: PlanTaskStatus) -> None:
        self._bound_connection().execute(
            "UPDATE goals SET status = ?, updated_at = datetime('now'), "
            "started_at = CASE WHEN ? = ? AND started_at IS NULL THEN datetime('now') ELSE started_at END, "
            "completed_at = CASE WHEN ? IN (?, ?) THEN datetime('now') END "
            "WHERE goal_id = ?",
            (
                status.value, status.value, PlanTaskStatus.IN_PROGRESS.value,
                status.value, PlanTaskStatus.DONE.value, PlanTaskStatus.CANCELLED.value,
                self.goal_id,
            ),
        )
        self.status = status.value