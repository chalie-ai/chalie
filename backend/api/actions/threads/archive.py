from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadArchiveChange
from api.response.threads import ThreadArchive
from api.thread_scope import ThreadScope
from services.thread_archive_service import ThreadArchiveService
from services.thread_menu_service import ThreadMenuService


class ThreadsArchive(Action):
    """Archives a thread or brings it back to the thread list."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadArchiveChange
    response_dto = {
        "post": DocumentedResponse(
            ThreadArchive,
            extras=((404, "Thread not found"), (409, ThreadArchiveService.SCHEDULE)),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        change = cast("ThreadArchiveChange", data)
        turn_id = cast("int", id)
        ThreadMenuService.archive(scope.config, turn_id, change.archived)
        return ThreadArchive(thread_id=turn_id, archived=change.archived).single()
