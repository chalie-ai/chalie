# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""``POST /api/threads/edit/<turn_id>`` — rewrite a waiting message while it waits.

A message sent into a lane that is busy waits in the message queue; the turn
that will open with it has not opened yet, so until the drain takes the row the
person who sent it can still change what it says. The row is the one waiting on
the thread in the url, on the channel the request is scoped to, and only the
person's own — an agent's waiting reply is not the person's to rewrite. The text
is replaced in place: the row's id is what a ``wait=True`` caller's future is
keyed by, and the documents attached to the message stay attached. Once the
drain has taken the row that text is already the assistant's to answer, so the
edit is a 409 rather than a silent rewrite of a turn in flight; empty text is a
400, since there is nothing for a turn to answer. A successful edit pushes the
same ``message_queue`` signal an enqueue does, so every open surface refetches
its pending list."""

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadQueueEditChange
from api.response.threads import ThreadQueueEdit
from api.thread_scope import ThreadScope
from exceptions import ConflictError, EndpointError
from models.turn_signal import TurnSignal
from services.message_queue_service import MessageQueueService
from services.websocket import Websocket


class ThreadsEdit(Action):
    """Replaces the text of the message the person has waiting on one thread's lane."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadQueueEditChange
    response_dto = {
        "post": DocumentedResponse(
            ThreadQueueEdit,
            extras=(
                (409, "That message has already started, so it can't be edited."),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Rewrite the waiting message on this thread's lane, in place."""
        scope = ThreadScope.from_query()
        change = cast("ThreadQueueEditChange", data)
        turn_id = cast("int", id)
        message = change.message.strip()
        if not message:
            raise EndpointError("A message can't be empty")
        edited = MessageQueueService.edit_user_message(scope.channel, turn_id, message)
        if edited is None:
            raise ConflictError("That message has already started, so it can't be edited.")
        Websocket.broadcast(TurnSignal.queued(scope.type, turn_id))
        return ThreadQueueEdit(turn_id=turn_id, message=edited).single()
