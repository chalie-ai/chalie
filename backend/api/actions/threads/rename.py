"""``/api/threads/rename/<turn_id>`` — give a thread a name of the user's own.

Covers:
- POST → rename the thread: the label it carries on the thread list and in its
  open view. The name replaces the generated one, which is never written over a
  name already set. An empty name, or one over the word ceiling the generated
  names keep to, is refused (422) rather than shortened.
"""

from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadRenameChange
from api.response.threads import ThreadRename
from api.thread_scope import ThreadScope
from exceptions import NotFoundError
from models.thread import Thread


class ThreadsRename(Action):
    """Renames a thread: its label on the thread list and in its open view."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadRenameChange
    response_dto = {
        "post": DocumentedResponse(ThreadRename, extras=((404, "Thread not found"),)),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Rename the thread: its label on the thread list and in its open view."""
        channel = ThreadScope.from_query().channel
        change = cast("ThreadRenameChange", data)
        turn_id = cast("int", id)
        if not Thread.set_summary(channel, turn_id, change.name):
            raise NotFoundError("Thread not found")
        return ThreadRename(turn_id=turn_id, gist=change.name).single()
