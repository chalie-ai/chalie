# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from collections.abc import Sequence
from typing import ClassVar, Self, cast

from configs.enums.channels import Channel
from models.model import Model


class Agent(Model):
    """One spawned subagent, keyed by ``agent_id`` — the number the model uses."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "agent_id", "spawned_by_channel", "spawned_in_turn", "type", "prompt",
        "status", "response_id", "turn_id", "context_id", "model",
    )

    @classmethod
    def get_table(cls) -> str:
        return "agents"

    RUNNING: ClassVar[str] = "running"
    DONE: ClassVar[str] = "done"
    CANCELLED: ClassVar[str] = "cancelled"
    FAILED: ClassVar[str] = "failed"

    agent_id: int
    spawned_by_channel: str
    spawned_in_turn: int
    type: str
    prompt: str
    status: str
    response_id: int | None
    turn_id: int
    context_id: int | None
    model: str | None

    @property
    def channel(self) -> str:
        return Channel.for_agent(self.type, self.agent_id)

    def insert(self) -> Self:
        self.status = self.RUNNING
        cursor = self._bound_connection().execute(
            "INSERT INTO agents (spawned_by_channel, spawned_in_turn, type, prompt, status, turn_id, context_id, model) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            (
                self.spawned_by_channel, self.spawned_in_turn, self.type, self.prompt, self.status,
                self.turn_id, self.context_id, None,
            ),
        )
        self.agent_id = cast("int", cursor.lastrowid)
        self.response_id = None
        self.model = None
        return self

    @classmethod
    def by_id(cls, agent_id: int) -> Agent | None:
        return cls.filter("agent_id", agent_id).first()

    @classmethod
    def running(cls) -> Sequence[Agent]:
        return cls.filter("status", cls.RUNNING).order_by("agent_id ASC").get()

    @classmethod
    def spawned_by(cls, channel: str) -> Sequence[Agent]:
        return cls.filter("spawned_by_channel", channel).order_by("agent_id ASC").get()

    @classmethod
    def spawned_on(cls, channel: str, turn_id: int) -> Sequence[Agent]:
        return (
            cls.filter("spawned_by_channel", channel)
            .filter("spawned_in_turn", turn_id)
            .order_by("agent_id ASC")
            .get()
        )

    @classmethod
    def running_spawned(cls, channel: str, turn_id: int) -> list[Agent]:
        return (
            cls.filter("spawned_by_channel", channel)
            .filter("spawned_in_turn", turn_id)
            .filter("status", cls.RUNNING)
            .get()
        )

    @classmethod
    def in_progress(cls, channel: str, turn_id: int, messaged: Sequence[int]) -> list[Agent]:
        return [
            *cls.running_spawned(channel, turn_id),
            *cls.filter_in("agent_id", messaged).filter("status", cls.RUNNING).get(),
        ]

    def record_model(self, model: str) -> None:
        self.filter("agent_id", self.agent_id).update(model=model)
        self.model = model

    @classmethod
    def resume(cls, agent_id: int) -> bool:
        moved = (
            cls.filter("agent_id", agent_id)
            .filter_in("status", (cls.DONE, cls.CANCELLED, cls.FAILED))
            .update(status=cls.RUNNING)
        )
        return moved > 0

    @classmethod
    def end(cls, agent_id: int, turn_id: int, status: str, response_id: int | None) -> bool:
        moved = (
            cls.filter("agent_id", agent_id)
            .filter("turn_id", turn_id)
            .filter("status", cls.RUNNING)
            .update(status=status, response_id=response_id)
        )
        return moved > 0

    @classmethod
    def cancel(cls, agent_id: int) -> bool:
        moved = cls.filter("agent_id", agent_id).filter("status", cls.CANCELLED, "!=").update(status=cls.CANCELLED)
        return moved > 0
