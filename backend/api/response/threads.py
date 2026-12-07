from __future__ import annotations

from datetime import datetime

from api.dto.attachment import Attachment
from api.dto.message import Message, ReplyFrom

from .asks import OpenAskResponse
from .response import Response


class ThreadSummary(Response):
    """One collapsed feed row: the thread's id, last activity, preview, row count,
    gist, type, project, unread flag and context size."""

    turn_id: int | None = None
    last_activity_at: str | None = None
    preview: str
    row_count: int
    gist: str | None = None
    type: str
    project_id: int | None = None
    unread: bool = False
    context_size: float | None = None


class TurnBlock(Response):
    """One turn's full block — the single read, every batch entry and the WS
    refetch all return this shape."""

    turn_id: int
    gist: str | None = None
    preview: str
    last_activity_at: str | None = None
    working: bool
    duration_ms: int
    messages: list[Message]
    type: str | None
    channel: str | None = None
    crashed: bool = False
    cancelled: bool = False
    archived: bool = False
    project_id: int | None = None
    unread: bool = False
    context_size: float | None = None
    questions: list[OpenAskResponse] = []


class ThreadBatch(Response):
    """``GET /api/threads/batch`` body — many turn blocks in one round-trip."""

    blocks: list[TurnBlock]


class ThreadSettings(Response):
    """``/api/threads/settings/<turn_id>`` body — the model and thinking level
    the thread's next message runs on."""

    provider_id: int | None
    thinking_level: str
    turn_id: int | None


class ThreadArchive(Response):
    """``/api/threads/archive/<turn_id>`` body — whether the thread is now
    archived."""

    turn_id: int
    archived: bool


class ThreadRename(Response):
    """``/api/threads/rename/<turn_id>`` body — the thread's new name."""

    turn_id: int
    gist: str


class ThreadProject(Response):
    """``/api/threads/project/<turn_id>`` body — where the thread is filed."""

    turn_id: int
    project_id: int | None


class ThreadRead(Response):
    """``/api/threads/read/<turn_id>`` body — the thread is read up to its
    newest row."""

    turn_id: int
    unread: bool


class TurnExecution(Response):
    """One turn's DB-backed lifecycle row, returned by ``POST /api/threads/<turn_id>``:
    the row the send writes before responding, broadcast on every state flip."""

    id: int
    channel: str
    type: str | None
    turn_id: int
    started_at: datetime
    ended_at: datetime | None
    cancel_requested: bool
    state: str
    stop_reason: str | None
    input_id: int | None


class TurnSendResult(Response):
    """What ``POST /api/threads/<turn_id>`` did with the message: opened it as a turn
    at once, or held it in the queue of a busy lane."""

    queued: bool
    thread_id: int
    execution: TurnExecution | None = None


class QueuedMessage(Response):
    """One message waiting on its lane (channel + thread) while it is busy —
    a row of the ``message_queue`` table."""

    thread_id: int
    role: str
    message: str
    attachments: list[Attachment]
    time: datetime
    reply_from: ReplyFrom | None = None


class ThreadQueue(Response):
    """``GET /api/threads/queue`` body — every message waiting on the
    channel's lanes, oldest first."""

    messages: list[QueuedMessage]


class ThreadQueueEdit(Response):
    """Result of ``POST /api/threads/edit/<turn_id>`` — the lane whose waiting
    message was replaced, and the text it now holds."""

    turn_id: int
    message: str


class TurnStopResult(Response):
    """200 ack for ``DELETE /api/threads/<turn_id>`` (turn interrupt): whether a live
    turn was stopped, else why there was nothing to stop."""

    cancelled: bool | None = None
    reason: str | None = None
