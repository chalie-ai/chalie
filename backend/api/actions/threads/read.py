from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.threads import ThreadRead
from api.thread_scope import ThreadScope
from exceptions import NotFoundError
from models.thread import Thread


class ThreadsRead(Action):
    """Marks a thread read up to the newest transcript row it holds."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    response_dto = {
        "post": DocumentedResponse(
            ThreadRead,
            extras=((404, "Thread not found"),),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        channel = ThreadScope.from_query().channel
        turn_id = cast("int", id)
        if Thread.owned(channel, turn_id, cast(int, g.user_id)) is None:
            raise NotFoundError("Thread not found")
        if not Thread.mark_read(channel, turn_id):
            raise NotFoundError("Thread not found")
        return ThreadRead(thread_id=turn_id, unread=False).single()
