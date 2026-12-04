# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Active-record row for the ``message_queue`` table — every message a person
or an agent sends, waiting here while its lane is busy.

``role`` is who sent it (``'user'`` for the person, a subagent's own channel
for a subagent, ``'schedule'`` for a schedule's fire, ``'external_agent'``
for an outside agent). ``thread_id`` 0 is the main lane (a fresh message);
X is a reply into thread X. One row per (channel, role, thread_id): a second
message from the same sender into the same lane is appended to the waiting
one.
``files`` is a JSON list of documents-relative paths. Holds no mp and calls
no service.
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import ClassVar, cast

from models.model import Model


class MessageQueue(Model):
    """One message waiting on its lane (channel + thread) while it is busy."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "channel", "role", "thread_id", "message", "files",
        "tool_call_id", "origin", "response_id", "hidden", "time",
    )

    @classmethod
    def get_table(cls) -> str:
        return "message_queue"

    channel: str
    # 'user', a subagent's own channel, 'schedule' or 'external_agent'.
    role: str
    # 0 is the main lane (a fresh message); X is a reply into thread X.
    thread_id: int
    message: str
    # JSON list of documents-relative paths, or None when it carries none.
    files: str | None
    # The tool_calls row that sent the message, if any.
    tool_call_id: int | None
    # The JSON of the sender's origin, where its turn's prompts land, if any.
    origin: str | None
    # The transcript row of the subagent answer the message carries, if any.
    response_id: int | None
    # True for a message whose turn opens with no input row (a hidden-input
    # turn, such as the disclosure that loops the person in on an outside
    # agent's exchange); the pending read never shows it.
    hidden: bool
    time: str

    @classmethod
    def waiting(cls, channel: str, role: str, thread_id: int) -> MessageQueue | None:
        """The one row waiting for that (channel, role, thread_id) key, or ``None``."""
        return cls.filter("channel", channel).filter("role", role).filter("thread_id", thread_id).first()

    @classmethod
    def oldest(cls, channel: str, thread_id: int) -> MessageQueue | None:
        """The lane's oldest waiting row, or ``None`` when the lane holds none."""
        return cls.filter("channel", channel).filter("thread_id", thread_id).order_by("time ASC, id ASC").first()

    @classmethod
    def lanes(cls, channel: str) -> list[int]:
        """The distinct ``thread_id`` lanes holding rows on ``channel``, ascending."""
        ids = cast("list[int]", cls.filter("channel", channel).pluck("thread_id"))
        return sorted(set(ids))

    @classmethod
    def channels(cls) -> set[str]:
        """Every channel holding at least one waiting row."""
        return {str(c) for c in cls.all().pluck("channel")}

    @classmethod
    def on_channel(cls, channel: str) -> Sequence[MessageQueue]:
        """Every row on ``channel``, oldest first."""
        return cls.filter("channel", channel).order_by("time ASC, id ASC").get()
