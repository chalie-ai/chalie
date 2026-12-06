"""``/api/threads/read/<turn_id>`` — tell the server the person has read a thread.

Covers:
- POST → mark the thread read: the newest transcript row it holds becomes the
  row the person read up to, so the feed stops reporting it unread on every
  device and its unread dot clears. Nothing is written to the transcript and
  nothing is returned but the ack — the flag itself is the feed's
  (``GET /api/threads/all``), which reads it off the thread's row. Marking read
  is not writing into the thread, so an archived thread takes it too: opening
  one to read it stays allowed even though a message into it is refused. A
  thread the person never had is a 404.
"""

from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.threads import ThreadRead
from api.thread_scope import ThreadScope
from exceptions import NotFoundError
from models.thread import Thread


class ThreadsRead(Action):
    """Marks a thread read up to the newest transcript row it holds."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    # No request_dto: the turn in the path is the whole request, so there is no
    # body to validate and the base sends the handler None.
    response_dto = {
        "post": DocumentedResponse(
            ThreadRead,
            extras=((404, "Thread not found"),),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Mark the thread read up to its newest row, and answer that it is read."""
        channel = ThreadScope.from_query().channel
        turn_id = cast("int", id)
        if not Thread.mark_read(channel, turn_id):
            raise NotFoundError("Thread not found")
        return ThreadRead(turn_id=turn_id, unread=False).single()
