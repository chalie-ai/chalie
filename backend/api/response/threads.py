from __future__ import annotations

from datetime import datetime

from api.dto.attachment import Attachment
from api.dto.message import Message, ReplyFrom

from .asks import OpenAskResponse
from .response import Response


class ThreadSummary(Response):
    """One collapsed feed row of the thread list."""

    thread_id: int | None = None
    last_activity_at: str | None = None
    preview: str
    row_count: int
    gist: str | None = None
    type: str
    project_id: int | None = None
    unread: bool = False
    context_size: float | None = None


class ThreadBlock(Response):
    """One thread's head: its state and the ids of its newest turns, oldest first."""

    thread_id: int
    gist: str | None = None
    preview: str
    last_activity_at: str | None = None
    working: bool
    duration_ms: int
    turns: list[int]
    last_row_id: int = 0
    has_more: bool = False
    type: str | None
    channel: str | None = None
    crashed: bool = False
    crash_note: str | None = None
    cancelled: bool = False
    archived: bool = False
    project_id: int | None = None
    unread: bool = False
    context_size: float | None = None
    model: str | None = None
    questions: list[OpenAskResponse] = []


class ThreadBatch(Response):
    """``GET /api/threads/batch`` body — many thread heads in one round-trip."""

    blocks: list[ThreadBlock]


class Turn(Response):
    """One turn: its opening message and every step until the model stopped answering it."""

    turn_id: int
    thread_id: int
    messages: list[Message]


class ThreadSettings(Response):
    """``/api/threads/settings/<turn_id>`` body: the model and thinking level of the thread's next message."""

    provider_id: int | None
    thinking_level: str
    thread_id: int | None


class ThreadArchive(Response):
    """``/api/threads/archive/<turn_id>`` body — whether the thread is now archived."""

    thread_id: int
    archived: bool


class ThreadRename(Response):
    """``/api/threads/rename/<turn_id>`` body — the thread's new name."""

    thread_id: int
    gist: str


class ThreadProject(Response):
    """``/api/threads/project/<turn_id>`` body — where the thread is filed."""

    thread_id: int
    project_id: int | None


class ThreadRead(Response):
    """``/api/threads/read/<turn_id>`` body — the thread is read up to its newest row."""

    thread_id: int
    unread: bool


class ThreadDelete(Response):
    """``/api/threads/delete/<turn_id>`` body — the thread that is gone for good."""

    thread_id: int
    type: str


class ThreadFork(Response):
    """``/api/threads/fork/<turn_id>`` body — the new thread, by row id and turn number."""

    id: int
    turn_id: int
    type: str


class TurnExecution(Response):
    """One turn's DB-backed lifecycle row, returned by ``POST /api/threads/<turn_id>``."""

    id: int
    channel: str
    type: str | None
    thread_id: int
    started_at: datetime
    ended_at: datetime | None
    cancel_requested: bool
    state: str
    stop_reason: str | None
    input_id: int | None


class TurnSendResult(Response):
    """What ``POST /api/threads/<turn_id>`` did with the message."""

    queued: bool
    thread_id: int
    execution: TurnExecution | None = None


class QueuedMessage(Response):
    """One message waiting on its busy lane (channel + thread)."""

    thread_id: int
    role: str
    message: str
    attachments: list[Attachment]
    time: datetime
    reply_from: ReplyFrom | None = None


class ThreadQueue(Response):
    """``GET /api/threads/queue`` body — every message waiting on the channel's lanes, oldest first."""

    messages: list[QueuedMessage]


class ThreadQueueEdit(Response):
    """Result of ``POST /api/threads/edit/<turn_id>``: the lane whose waiting message was replaced."""

    thread_id: int
    message: str


class TurnStopResult(Response):
    """200 ack for ``DELETE /api/threads/<turn_id>`` (turn interrupt)."""

    cancelled: bool | None = None
    reason: str | None = None
