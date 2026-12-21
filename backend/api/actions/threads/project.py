from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadProjectChange
from api.response.threads import ThreadProject
from api.thread_scope import ThreadScope
from services.thread_menu_service import ThreadMenuService


class ThreadsProject(Action):
    """Files a thread under one of the person's projects, or under none."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadProjectChange
    response_dto = {
        "post": DocumentedResponse(
            ThreadProject,
            extras=(
                (404, "Thread not found"),
                (409, "This thread is archived. Restore it to continue."),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        change = cast("ThreadProjectChange", data)
        turn_id = cast("int", id)
        ThreadMenuService.set_project(scope.config, turn_id, change.project_id)
        return ThreadProject(thread_id=turn_id, project_id=change.project_id).single()
