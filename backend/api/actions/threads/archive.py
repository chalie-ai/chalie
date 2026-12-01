"""``/api/threads/archive/<turn_id>`` — make a thread read-only, or bring it back.

Covers:
- POST → archive the thread (``archived: true``) or restore it (``false``).
  Archiving hides the thread from the list and closes it: a turn already
  working keeps working and nothing is deleted, but the thread takes nothing
  new — no message from the user, no late answer from a subagent — and
  nothing brings it back except restoring it. Archiving is refused while the
  thread is still working, or while an answer is still to come from a
  subagent — one it spawned, or one it sent a message to, whether it is
  working or waiting for its caller's reply. The list itself is
  ``GET /api/threads/all``; ``archived=1`` reads the archived threads.
"""

from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from abilities.message_subagent import awaits_reply
from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadArchiveChange
from api.response.threads import ThreadArchive
from api.thread_scope import ThreadScope
from exceptions import ConflictError, NotFoundError
from models.thread import Thread
from models.turn_execution import TurnExecution


class ThreadsArchive(Action):
    """Archives a thread or brings it back to the thread list."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = ThreadArchiveChange
    response_dto = {
        "post": DocumentedResponse(
            ThreadArchive,
            extras=((404, "Thread not found"), (409, "Thread is still working")),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Archive the thread, or bring it back to the thread list."""
        channel = ThreadScope.from_query().channel
        change = cast("ThreadArchiveChange", data)
        turn_id = cast("int", id)
        if change.archived:
            if TurnExecution.open_turn(channel, turn_id) is not None:
                raise ConflictError("This thread is still working. Archive it once it finishes.")
            if awaits_reply(channel, turn_id):
                raise ConflictError("A subagent in this thread is still working. Archive it once it finishes.")
        if not Thread.set_archived(channel, turn_id, change.archived):
            raise NotFoundError("Thread not found")
        return ThreadArchive(turn_id=turn_id, archived=change.archived).single()
