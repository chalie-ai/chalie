"""``/api/threads/archive/<turn_id>`` — hide a thread from the thread list, or bring it back.

Covers:
- POST → archive the thread (``archived: true``) or restore it (``false``).
  Archiving only hides it: a turn still working keeps working, nothing is
  deleted, and the thread's next row — the user's next message, an agent's
  late answer — brings it back to the list. The list itself is
  ``GET /api/threads/all``; ``archived=1`` reads the archived threads.
"""

from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadArchiveChange
from api.response.threads import ThreadArchive
from api.thread_scope import ThreadScope
from exceptions import NotFoundError
from models.thread import Thread


class ThreadsArchive(Action):
    """Archives a thread or brings it back to the thread list."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadArchiveChange
    response_dto = {
        "post": DocumentedResponse(ThreadArchive, extras=((404, "Thread not found"),)),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Archive the thread, or bring it back to the thread list."""
        channel = ThreadScope.from_query().channel
        change = cast("ThreadArchiveChange", data)
        turn_id = cast("int", id)
        if not Thread.set_archived(channel, turn_id, change.archived):
            raise NotFoundError("Thread not found")
        return ThreadArchive(turn_id=turn_id, archived=change.archived).single()
