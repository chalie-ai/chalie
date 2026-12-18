from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.threads import ThreadFork
from api.thread_scope import ThreadScope
from services.thread_menu_service import ThreadMenuService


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
        forked = ThreadMenuService.fork(scope.config, turn_id)
        return ThreadFork(id=forked.id, turn_id=forked.turn_id, type=scope.type).single()
