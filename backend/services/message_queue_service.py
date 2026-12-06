# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""MessageQueueService — the write doors of the ``message_queue`` table.

Every message a person or an agent sends lands here while its lane
(channel + thread) is busy, one row per (channel, role, thread_id).
:meth:`enqueue` is the only door: a sender with no row waiting on the lane
gets one; the same sender's next message into the same lane is appended to
the waiting one; an identical repeat — a schedule firing again, a person
sending the same text twice — is ignored rather than stacked. ``files`` is
a JSON list of documents-relative paths, ``None`` when the message carries
none. No mp, no WS: the callers hold the transaction (``save`` never
commits, so an enqueue inside one of their ``BEGIN IMMEDIATE`` blocks rolls
back with it).

:meth:`edit_user_message` is the one door a surface uses to rewrite a
waiting message's text. Unlike enqueue it owns its transaction: the check
that the lane still waits and the write of the new text are one unit, with
the drain that takes the row competing with them, and the row is changed in
place — a delete and reinsert would orphan the future a ``wait=True``
caller holds on the row's id.
"""

from __future__ import annotations

import json
from typing import cast

from models.message_queue import MessageQueue
from services.database import Database


class MessageQueueService:
    """The queue's write path: keep one waiting row per (channel, role, lane)."""

    @classmethod
    def enqueue(
        cls,
        channel: str,
        role: str,
        thread_id: int,
        text: str,
        *,
        files: list[str] | None = None,
        tool_call_id: int | None = None,
        origin: dict[str, object] | None = None,
        response_id: int | None = None,
        hidden: bool = False,
    ) -> bool:
        """Put ``text`` into the (channel, role, thread_id) lane's queue, or
        merge it into the row already waiting there; ``True`` when the lane's
        waiting row changed, ``False`` when nothing did.

        No row waits on the lane → insert one (``files`` as a JSON list,
        ``None`` when it carries none; ``origin`` as JSON, ``None`` when it
        is ``None``; ``hidden`` stored as given; the schema default stamps
        ``time``) and return ``True``.
        A row waits and the new message carries no files and changes
        nothing — the row is exactly this text, or already ends with it
        (a schedule firing again, a person sending the same text twice) →
        change nothing and return ``False``. Otherwise the message is
        appended to the waiting one, ``\n\n``-separated, its files
        concatenated after the waiting row's, and ``tool_call_id`` /
        ``origin`` / ``response_id`` replaced only when the new value is not
        ``None``; the row's ``time`` and ``hidden`` are kept and it is saved, and
        ``True`` is returned."""
        new_files = files or []
        row = MessageQueue.waiting(channel, role, thread_id)
        if row is None:
            MessageQueue(
                channel=channel,
                role=role,
                thread_id=thread_id,
                message=text,
                files=json.dumps(new_files) if new_files else None,
                tool_call_id=tool_call_id,
                origin=json.dumps(origin) if origin is not None else None,
                response_id=response_id,
                hidden=hidden,
            ).save()
            return True
        if not new_files and (row.message == text or row.message.endswith("\n\n" + text)):
            return False
        row.message = row.message + "\n\n" + text
        old_files: list[str] = cast("list[str]", json.loads(row.files)) if row.files else []
        merged = old_files + new_files
        row.files = json.dumps(merged) if merged else None
        if tool_call_id is not None:
            row.tool_call_id = tool_call_id
        if origin is not None:
            row.origin = json.dumps(origin)
        if response_id is not None:
            row.response_id = response_id
        row.save()
        return True

    @classmethod
    def edit_user_message(cls, channel: str, thread_id: int, text: str) -> str | None:
        """Replace the text of the person's own waiting message on a lane.

        ``thread_id`` is the lane the message waits on: ``0`` is the thread's
        main lane, a thread id a reply into that thread. The row is changed in
        place and nothing else about it — its id is what a ``wait=True``
        caller's future is keyed by, and the documents it carries stay attached.
        ``None`` when the lane holds nothing of the person's to edit: the drain
        took the row and opened the turn with it, so that text is already the
        assistant's to answer.

        The read and the write are one ``BEGIN IMMEDIATE`` transaction — the
        same helper the drain's ``_atomic`` wraps: whoever gets there first
        wins, and the other one is told the message already started."""
        with Database.transaction():
            row = MessageQueue.waiting(channel, "user", thread_id)
            if row is None:
                return None
            row.message = text
            row.save()
            return text
