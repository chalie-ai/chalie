"""Outbound DTOs for the threads endpoint group.

A turn (thread) is many transcript rows sharing one ``turn_id``. The feed
lists collapsed :class:`ThreadSummary` rows; :class:`TurnBlock` is one turn's
full rows plus the collapsed metadata the pill renders from, so a single fetch
fully determines a turn's render. Internal recency/row-count keys from the
query layer are never exposed.

Both shapes carry ``type`` — the ConfigType identity
(``user``/``scheduled``) they were resolved under. ``turn_id`` is
only unique PER TYPE, so a client that learns of a thread from the feed must
carry this forward rather than fall back to the ``user`` default and resolve
to the wrong channel. A delegate turn has no type: its block carries ``type``
null and the ``channel`` it was read by instead.
"""

from __future__ import annotations

from datetime import datetime

from api.dto.attachment import Attachment
from api.dto.message import Message, ReplyFrom

from .response import Response


class ThreadSummary(Response):
    """One collapsed feed row: the thread's id, last-activity timestamp, opener
    preview, row count, one-sentence gist, the project it is filed under and
    whether it still holds anything unread. The internal recency sort key
    (the latest transcript row id) and the row it was read up to drive the
    server-side ordering and flag and are not exposed."""

    turn_id: int | None = None
    last_activity_at: str | None = None
    preview: str
    row_count: int
    gist: str | None = None
    type: str
    #: The project the thread is filed under; null is Uncategorised.
    project_id: int | None = None
    #: True while the thread holds a Chalie row newer than the one read up to.
    unread: bool = False
    #: What the thread's last kept response occupied of its model's window, as a
    #: fraction 0..1; null while the thread holds no reading at all.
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
    #: Set only on a delegate turn's block, read by channel rather than type.
    channel: str | None = None
    #: True when the turn's most recent execution ended CRASHED (unhandled step
    #: exception or a swept process death). Drives the FE "ended unexpectedly"
    #: note so a reply-less crash isn't mistaken for a normal empty turn.
    crashed: bool = False
    #: True when the turn's most recent execution was stopped. Drives the
    #: "stopped" note on a subagent's transcript panel.
    cancelled: bool = False
    #: True while archived: hidden from the list and taking no new messages until restored.
    archived: bool = False
    #: The project the thread is filed under; null is Uncategorised.
    project_id: int | None = None
    #: True when Chalie replied after the person last opened the thread.
    unread: bool = False
    #: What this turn's thread saw of its context: the fraction (0..1) the last
    #: response it kept occupied of the model's window. Null when the thread
    #: holds no reading — nothing has been kept on it yet.
    context_size: float | None = None


class ThreadBatch(Response):
    """``GET /api/threads/batch`` body — many turn blocks in one round-trip."""

    blocks: list[TurnBlock]


class ThreadSettings(Response):
    """``/api/threads/settings/<turn_id>`` body — the model and thinking level
    the thread's next message runs on."""

    #: The provider's id; null only when no provider is configured at all.
    provider_id: int | None
    #: ``auto``/``medium``/``high``.
    thinking_level: str
    #: The thread these settings belong to; null on a channel with no thread
    #: yet, where there is nothing to change until the first message.
    turn_id: int | None


class ThreadArchive(Response):
    """``/api/threads/archive/<turn_id>`` body — whether the thread is now
    archived."""

    turn_id: int
    #: True = hidden from the list, taking nothing new until the user restores it.
    archived: bool


class ThreadRename(Response):
    """``/api/threads/rename/<turn_id>`` body — the thread's new name."""

    turn_id: int
    #: The thread's label, as the thread list and its open view show it.
    gist: str


class ThreadProject(Response):
    """``/api/threads/project/<turn_id>`` body — where the thread is filed."""

    turn_id: int
    #: The project it now sits under; null is Uncategorised.
    project_id: int | None


class ThreadRead(Response):
    """``/api/threads/read/<turn_id>`` body — the thread is read up to its
    newest row."""

    turn_id: int
    #: Always false once the mark lands: the thread has nothing unread to show.
    unread: bool


class TurnExecution(Response):
    """One turn's DB-backed lifecycle row, returned by ``POST /api/threads/<turn_id>``.

    The send opens this row synchronously — the request thread writes it before
    responding — so the surface holds the turn handle inline with no websocket
    round-trip. It is exactly the payload the turn's TurnExecutionService
    broadcasts on every state flip, so no surface ever reconciles two versions
    of what a turn execution looks like. ``started_at``/``ended_at`` are
    persisted as ISO-8601 strings; pydantic parses them and the base re-emits
    canonical ISO-8601 UTC, so handlers never call ``.isoformat()``.
    """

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
    """What ``POST /api/threads/<turn_id>`` did with the message.

    A lane (the main lane ``0``, or thread ``X``) with nothing working opens
    the message as a turn at once: ``queued`` is False, ``thread_id`` is the
    turn it opened and ``execution`` is that turn's lifecycle row, written
    before the response so the surface holds the handle with no websocket
    round-trip. A lane with a turn working, or with a message already
    waiting, keeps the message in the queue instead: ``queued`` is True,
    ``thread_id`` names the lane it waits in and ``execution`` is null — the
    message opens its own turn when the lane frees up.
    """

    queued: bool
    thread_id: int
    execution: TurnExecution | None = None


class QueuedMessage(Response):
    """One message waiting on its lane (channel + thread) while it is busy —
    a row of the ``message_queue`` table. ``thread_id`` 0 is the main lane
    (a fresh message); X is a reply into thread X. ``role`` is who sent it:
    ``"user"`` for the person, ``"schedule"`` for a schedule's fire,
    otherwise the sending subagent's channel.
    ``attachments`` are the documents-relative files it carries, each the
    shape the thread feed renders. ``reply_from`` names the subagent a
    waiting reply or message came from, as on a stored row; ``None`` for
    the person's own rows. ``time`` is the row's enqueue instant —
    stamped by SQLite ``datetime('now')`` as UTC without a zone suffix —
    which the base re-emits as ISO-8601 UTC with its offset, like
    :class:`TurnExecution`'s ``started_at``."""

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
    """200 ack for ``DELETE /api/threads/<turn_id>`` (turn interrupt).

    ``cancelled`` is True when a live turn was stopped, else ``reason`` is
    ``"no_active_turn"`` — an idle or finished turn_id is a harmless ack, never
    a 404, since a turn ends on its own and the stop button would otherwise
    error on a benign race. The cancelled row itself reaches the surface on the
    lifecycle websocket channel every other state flip uses.
    """

    cancelled: bool | None = None
    reason: str | None = None
