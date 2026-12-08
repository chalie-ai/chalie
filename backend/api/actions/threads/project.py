from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadProjectChange
from api.response.threads import ThreadProject
from api.thread_scope import ThreadScope
from exceptions import NotFoundError, ThreadArchived
from models.project import Project
from models.thread import Thread

_PROJECT_MISSING = "That project doesn't exist."


class ThreadsProject(Action):
    """Files a thread under one of the person's projects, or under none."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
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
        channel = ThreadScope.from_query().channel
        change = cast("ThreadProjectChange", data)
        turn_id = cast("int", id)
        thread = Thread.of(channel, turn_id)
        if thread is None:
            raise NotFoundError("Thread not found")
        if thread.archived:
            raise ThreadArchived(channel, turn_id)
        if change.project_id is not None and Project.get(change.project_id) is None:
            return ThreadProject.failure(_PROJECT_MISSING), 422
        if not Thread.set_project(channel, turn_id, change.project_id):
            raise NotFoundError("Thread not found")
        return ThreadProject(thread_id=turn_id, project_id=change.project_id).single()
