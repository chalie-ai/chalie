# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from collections.abc import Sequence
from typing import ClassVar

from configs.enums.channels import delegate_type
from models.message_queue import MessageQueue
from models.model import Model
from models.query import Query
from models.transcript import Transcript


class TurnExecution(Model):
    """One ``turn_executions`` row: is this turn still running, and did someone
    ask it to stop."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "channel", "type", "turn_id", "started_at", "ended_at",
        "cancel_requested", "state", "stop_reason", "input_id",
    )

    @classmethod
    def get_table(cls) -> str:
        return "turn_executions"

    WORKING: ClassVar[str] = "working"
    COMPLETED: ClassVar[str] = "completed"
    CANCELLED: ClassVar[str] = "cancelled"
    CRASHED: ClassVar[str] = "crashed"

    PROVIDER_FAILED: ClassVar[str] = (
        "The AI provider failed to respond after several attempts. Please try again in a moment."
    )

    channel: str
    type: str | None
    turn_id: int
    started_at: str
    ended_at: str | None
    cancel_requested: bool
    state: str
    stop_reason: str | None
    input_id: int | None

    @classmethod
    def _turn_rows(cls, channel: str, turn_id: int) -> Query[TurnExecution]:
        return cls.filter("channel", channel).filter("turn_id", turn_id).filter("input_id", None, "IS NOT")

    @classmethod
    def open_turn(cls, channel: str, turn_id: int) -> "TurnExecution | None":
        return cls._turn_rows(channel, turn_id).filter("ended_at", None, "IS").first()

    @classmethod
    def open_on(cls, channel: str) -> "TurnExecution | None":
        return cls.filter("channel", channel).filter("ended_at", None, "IS").first()

    @classmethod
    def lane_open(cls, channel: str, type_: str, thread_id: int) -> "TurnExecution | None":
        if thread_id <= 0:
            return None
        return (
            cls.filter("channel", channel).filter("type", type_).filter("ended_at", None, "IS")
            .filter("turn_id", thread_id).first()
        )

    @classmethod
    def open_for_role(cls, channel: str, role: str) -> "TurnExecution | None":
        for row in cls.filter("channel", channel).filter("ended_at", None, "IS").get():
            if row.input_id is None:
                continue
            opened = Transcript.get(row.input_id)
            if opened is not None and opened.role == role:
                return row
        return None

    @classmethod
    def open_rows(cls) -> Sequence["TurnExecution"]:
        return cls.filter("ended_at", None, "IS").get()

    @classmethod
    def drops_orphans(cls, channel: str, turn_id: int) -> bool:
        if delegate_type(channel) is not None or MessageQueue.oldest(channel, turn_id) is not None:
            return False
        latest = cls.latest(channel, turn_id)
        return latest is not None and latest.state == cls.CANCELLED

    @staticmethod
    def cancelled_orphan_cutoff(rows: Sequence[tuple[str, bool]]) -> int:
        cutoff = len(rows)
        while cutoff > 0 and rows[cutoff - 1] == ("user", False):
            cutoff -= 1
        return cutoff

    @classmethod
    def latest(cls, channel: str, turn_id: int) -> "TurnExecution | None":
        return cls._turn_rows(channel, turn_id).order_by("id DESC").limit(1).first()
