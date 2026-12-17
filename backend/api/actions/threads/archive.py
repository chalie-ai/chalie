from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadArchiveChange
from api.response.threads import ThreadArchive
from api.thread_scope import ThreadScope
from exceptions import ConflictError, NotFoundError
from models.thread import Thread
from services.thread_archive_service import ThreadArchiveService


class ThreadsArchive(Action):
    """Archives a thread or brings it back to the thread list."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadArchiveChange
    response_dto = {
        "post": DocumentedResponse(
            ThreadArchive,
            extras=((404, "Thread not found"), (409, "Thread is still working or belongs to a schedule")),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        channel = ThreadScope.from_query().channel
        change = cast("ThreadArchiveChange", data)
        turn_id = cast("int", id)
        if Thread.owned(channel, turn_id, cast(int, g.user_id)) is None:
            raise NotFoundError("Thread not found")
        if change.archived:
            reason = ThreadArchiveService.archive_refusal(channel, turn_id)
            if reason is not None:
                raise ConflictError(reason)
        if not Thread.set_archived(channel, turn_id, change.archived):
            raise NotFoundError("Thread not found")
        return ThreadArchive(thread_id=turn_id, archived=change.archived).single()
