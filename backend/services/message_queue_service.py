# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0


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
        user_id: int,
        files: list[str] | None = None,
        tool_call_id: int | None = None,
        origin: dict[str, object] | None = None,
        response_id: int | None = None,
    ) -> bool:
        new_files = files or []
        row = MessageQueue.waiting(channel, role, thread_id)
        if row is None:
            MessageQueue(
                channel=channel,
                role=role,
                thread_id=thread_id,
                user_id=user_id,
                message=text,
                files=json.dumps(new_files) if new_files else None,
                tool_call_id=tool_call_id,
                origin=json.dumps(origin) if origin is not None else None,
                response_id=response_id,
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
        with Database.transaction():
            row = MessageQueue.waiting(channel, "user", thread_id)
            if row is None:
                return None
            row.message = text
            row.save()
            return text
