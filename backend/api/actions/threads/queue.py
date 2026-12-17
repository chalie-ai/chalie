from __future__ import annotations

import json
from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from abilities.subtask_agent import reply_from
from api.action import Action
from api.dto.attachment import Attachment
from api.dto.message import ReplyFrom
from api.endpoint import DocumentedResponse
from api.response.threads import QueuedMessage, ThreadQueue
from api.thread_scope import ThreadScope
from exceptions import NotFoundError
from models.message_queue import MessageQueue
from models.thread import Thread
from services.time_utils import parse_utc
from services.turn_serializer_service import attachment_of


class ThreadsQueue(Action):
    """The read of every message waiting on the channel's lanes."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    response_dto = {"get": DocumentedResponse(ThreadQueue, not_found=False)}

    def get(self, id: int | str) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        user_id = cast(int, g.user_id)
        if not self.is_create(id) and Thread.owned(scope.channel, cast("int", id), user_id) is None:
            raise NotFoundError("Thread not found")
        rows = [row for row in MessageQueue.on_channel(scope.channel) if row.user_id == user_id]
        messages: list[QueuedMessage] = []
        for row in rows:
            files = json.loads(row.files) if row.files else []
            origin = reply_from(str(row.tool_call_id) if row.tool_call_id is not None else None, row.channel)
            messages.append(QueuedMessage(
                thread_id=row.thread_id,
                role=row.role,
                message=row.message,
                attachments=[Attachment.model_validate(a) for p in files if (a := attachment_of(p)) is not None],
                reply_from=ReplyFrom.model_validate(origin) if origin is not None else None,
                time=parse_utc(row.time),
            ))
        return ThreadQueue(messages=messages).single()
