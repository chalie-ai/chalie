from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.threads import ThreadFork
from api.thread_scope import ThreadScope
from exceptions import ConflictError, NotFoundError
from models.thread import Thread
from models.turn_signal import TurnSignal
from services.thread_archive_service import ThreadArchiveService
from services.thread_fork_service import ThreadForkService
from services.websocket import Websocket


def _guard(channel: str, turn_id: int) -> Thread:
    thread = Thread.owned(channel, turn_id, cast(int, g.user_id))
    if thread is None:
        raise NotFoundError("Thread not found")
    reason = ThreadArchiveService.refusal(channel, turn_id, "Fork")
    if reason is not None:
        raise ConflictError(reason)
    return thread


class ThreadsFork(Action):
    """Forks a thread: a new thread carrying a copy of its transcript."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    response_dto = {
        "post": DocumentedResponse(
            ThreadFork,
            extras=((404, "Thread not found"), (409, "Thread is still working")),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        turn_id = cast("int", id)
        forked = ThreadForkService.copy(scope.channel, turn_id, _guard)
        Websocket.send_to(cast(int, g.user_id), TurnSignal.upserted(scope.type, forked.turn_id))
        return ThreadFork(id=forked.id, turn_id=forked.turn_id, type=scope.type).single()
