# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadQueueEditChange
from api.response.threads import ThreadQueueEdit
from api.thread_scope import ThreadScope
from exceptions import ConflictError, EndpointError, NotFoundError
from models.thread import Thread
from models.turn_signal import TurnSignal
from services.message_queue_service import MessageQueueService
from services.websocket import Websocket


class ThreadsEdit(Action):
    """Replaces the text of the message the person has waiting on one thread's lane."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadQueueEditChange
    response_dto = {
        "post": DocumentedResponse(
            ThreadQueueEdit,
            extras=(
                (404, "Thread not found"),
                (409, "That message has already started, so it can't be edited."),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        change = cast("ThreadQueueEditChange", data)
        turn_id = cast("int", id)
        if Thread.owned(scope.channel, turn_id, cast(int, g.user_id)) is None:
            raise NotFoundError("Thread not found")
        message = change.message.strip()
        if not message:
            raise EndpointError("A message can't be empty")
        edited = MessageQueueService.edit_user_message(scope.channel, turn_id, message)
        if edited is None:
            raise ConflictError("That message has already started, so it can't be edited.")
        Websocket.send_to(cast(int, g.user_id), TurnSignal.queued(scope.type, turn_id))
        return ThreadQueueEdit(thread_id=turn_id, message=edited).single()
