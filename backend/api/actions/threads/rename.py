from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadRenameChange
from api.response.threads import ThreadRename
from api.thread_scope import ThreadScope
from services.thread_menu_service import ThreadMenuService


class ThreadsRename(Action):
    """Renames a thread: its label on the thread list and in its open view."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadRenameChange
    response_dto = {
        "post": DocumentedResponse(
            ThreadRename,
            extras=(
                (404, "Thread not found"),
                (409, "This thread is archived. Restore it to continue."),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        change = cast("ThreadRenameChange", data)
        turn_id = cast("int", id)
        name = ThreadMenuService.rename(scope.config, turn_id, change.name)
        return ThreadRename(thread_id=turn_id, gist=name).single()
