# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0


from __future__ import annotations

from collections.abc import Sequence
from typing import ClassVar, cast

from models.model import Model


class MessageQueue(Model):
    """One message waiting on its lane (channel + thread) while it is busy."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "channel", "role", "thread_id", "message", "files",
        "tool_call_id", "origin", "response_id", "time",
    )

    @classmethod
    def get_table(cls) -> str:
        return "message_queue"

    user_id: int
    channel: str
    role: str
    thread_id: int
    message: str
    files: str | None
    tool_call_id: int | None
    origin: str | None
    response_id: int | None
    time: str

    @classmethod
    def waiting(cls, channel: str, role: str, thread_id: int) -> MessageQueue | None:
        return cls.filter("channel", channel).filter("role", role).filter("thread_id", thread_id).first()

    @classmethod
    def oldest(cls, channel: str, thread_id: int) -> MessageQueue | None:
        return cls.filter("channel", channel).filter("thread_id", thread_id).order_by("time ASC, id ASC").first()

    @classmethod
    def lanes(cls, channel: str) -> list[int]:
        ids = cast("list[int]", cls.filter("channel", channel).pluck("thread_id"))
        return sorted(set(ids))

    @classmethod
    def channels(cls) -> set[str]:
        return {str(c) for c in cls.all().pluck("channel")}

    @classmethod
    def on_channel(cls, channel: str) -> Sequence[MessageQueue]:
        return cls.filter("channel", channel).order_by("time ASC, id ASC").get()
