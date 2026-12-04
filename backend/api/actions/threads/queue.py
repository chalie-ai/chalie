"""``GET /api/threads/queue`` — every message waiting on the channel's lanes.

A lane (channel + thread) with a turn working — or a message already
waiting — keeps new messages in the ``message_queue`` table until it frees
up, one row per (channel, role, thread_id). The surface reads this on boot
and on every ``message_queue`` websocket signal (the
:class:`~models.turn_signal.TurnSignal` frame that names only the lane whose
waiting message changed), so it can show each waiting message at the bottom
of its lane on any device — a refetch fully determines what waits, so the
signal itself carries no payload. A hidden row — a message whose turn opens
with no input row — is never listed.
"""

from __future__ import annotations

import json
from typing import ClassVar

from flask.typing import ResponseReturnValue

from abilities.subtask import reply_from
from api.action import Action
from api.dto.attachment import Attachment
from api.dto.message import ReplyFrom
from api.endpoint import DocumentedResponse
from api.response.threads import QueuedMessage, ThreadQueue
from api.thread_scope import ThreadScope
from models.message_queue import MessageQueue
from services.time_utils import parse_utc
from services.turn_serializer_service import attachment_of


class ThreadsQueue(Action):
    """The read of every message waiting on the channel's lanes."""

    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    response_dto = {"get": DocumentedResponse(ThreadQueue, not_found=False)}

    def get(self, id: int | str) -> ResponseReturnValue:
        """Every message waiting on the channel's lanes, oldest first.

        The read has no single subject — it covers the whole channel — so the
        captured id is the base's unused ``-1`` sentinel (as in
        :class:`ThreadsBatch`). The surface reads this on boot and on every
        ``message_queue`` websocket signal, so it can show each waiting
        message at the bottom of its lane on any device.

        Args:
            id: Unused — the queue is addressed by the channel query scope.

        Returns:
            ThreadQueue carrying one QueuedMessage per waiting row, oldest
            first (by ``time`` then ``id``). Hidden rows are never listed.
        """
        scope = ThreadScope.from_query()
        rows = MessageQueue.on_channel(scope.channel)
        messages: list[QueuedMessage] = []
        for row in rows:
            if row.hidden:
                continue
            files = json.loads(row.files) if row.files else []
            origin = reply_from(str(row.tool_call_id) if row.tool_call_id is not None else None, row.channel)
            messages.append(QueuedMessage(
                thread_id=row.thread_id,
                role=row.role,
                message=row.message,
                attachments=[Attachment.model_validate(a) for p in files if (a := attachment_of(p)) is not None],
                reply_from=ReplyFrom.model_validate(origin) if origin is not None else None,
                time=parse_utc(row.time),
            ))
        return ThreadQueue(messages=messages).single()
