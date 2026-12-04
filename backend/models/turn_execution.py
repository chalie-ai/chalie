# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Active-record model for one ``turn_executions`` row — the DB-backed lifecycle
of a single MessageProcessor turn (§4.1; §6.3/§6.5/§6.6/§6.7).

Pure CRUD (Rule-3 depth): no mp, no service, no WS. The state vocabulary and the
two open-row query scopes the ``TurnExecutionService`` reads through live here;
the emit/envelope and cross-instance cancel logic are the service's job.
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import ClassVar

from configs.enums.channels import delegate_type
from models.model import Model
from models.transcript import Transcript


class TurnExecution(Model):
    """One ``turn_executions`` row: is this turn still running, and did someone
    ask it to stop. Projection is the inherited full-field ``to_json`` — every
    field is a real column and nothing is hidden, so the JSON is BOTH the WS
    lifecycle frame AND the REST ``TurnExecutionDTO`` payload (dual shape, §6.3);
    ``type`` rides along because it is a column, not a transient envelope."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "channel", "type", "turn_id", "started_at", "ended_at",
        "cancel_requested", "state", "stop_reason", "input_id",
    )

    @classmethod
    def get_table(cls) -> str:
        return "turn_executions"

    #: The ``state`` vocabulary — one non-terminal, three terminal (DB CHECK, §6.5).
    WORKING: ClassVar[str] = "working"
    COMPLETED: ClassVar[str] = "completed"
    CANCELLED: ClassVar[str] = "cancelled"
    CRASHED: ClassVar[str] = "crashed"

    # Real columns (annotation-only; populated by Model.__init__ from kwargs /
    # hydrate, so mypy knows their types on attribute access from services).
    channel: str
    type: str | None
    turn_id: int
    started_at: str
    ended_at: str | None
    cancel_requested: bool
    state: str
    stop_reason: str | None
    #: The transcript row id of the input this execution was opened for;
    #: ``None`` when the turn wrote none (a hidden-input opener).
    input_id: int | None

    @classmethod
    def open_turn(cls, channel: str, turn_id: int) -> "TurnExecution | None":
        """The single live row for (channel, turn_id) — the cancel target (§6.7).
        ``turn_id`` is a per-channel monotonic counter, not globally unique, so
        the match is channel-scoped; ``ended_at IS NULL`` restricts it to the one
        still-running row (mirrors today's ``request_cancel_by_turn`` targeting)."""
        return (
            cls.filter("channel", channel)
            .filter("turn_id", turn_id)
            .filter("ended_at", None, "IS")
            .first()
        )

    @classmethod
    def open_on(cls, channel: str) -> "TurnExecution | None":
        """The execution still running on ``channel``, whichever turn it is,
        or ``None`` when the channel is idle."""
        return cls.filter("channel", channel).filter("ended_at", None, "IS").first()

    @classmethod
    def lane_open(cls, channel: str, type_: str, thread_id: int) -> "TurnExecution | None":
        """The execution still running in thread ``thread_id`` of ``channel``,
        or ``None`` when its lane is idle: lane X is busy while any execution
        of turn X runs. Lane 0 — the main lane, where a message opens a new
        thread — is never busy, so a new thread never waits on another.
        Filtering by ``type`` keeps helper turns (whose ``type`` is NULL) out
        of the busy check."""
        if thread_id <= 0:
            return None
        return (
            cls.filter("channel", channel).filter("type", type_).filter("ended_at", None, "IS")
            .filter("turn_id", thread_id).first()
        )

    @classmethod
    def open_for_role(cls, channel: str, role: str) -> "TurnExecution | None":
        """The execution still running on ``channel`` whose input row was
        written by ``role``, or ``None`` when no such turn works. Runs that
        start with no input row, or on another sender's row — the memory step
        that follows a turn, whose input row's role is ``memory`` — do not
        count."""
        for row in cls.filter("channel", channel).filter("ended_at", None, "IS").get():
            if row.input_id is None:
                continue
            opened = Transcript.get(row.input_id)
            if opened is not None and opened.role == role:
                return row
        return None

    @classmethod
    def open_rows(cls) -> Sequence["TurnExecution"]:
        """Every row a killed process left open (``ended_at IS NULL``) — the boot
        orphan sweep reads these and stamps each ``crashed`` (§6.6: a real DB read,
        never a fabricated in-memory row). ``Sequence``, not ``list``: ``Query.get()``
        actually returns ``list[Self]`` (a subclass's own type), and ``list`` is
        invariant while ``Sequence`` is covariant — a plain ``list[TurnExecution]``
        return annotation here does not accept that (pyright reportReturnType)."""
        return cls.filter("ended_at", None, "IS").get()

    @classmethod
    def cancelled_orphan_cutoff(cls, rows: Sequence[tuple[str, bool]], latest: "TurnExecution | None") -> int:
        """How many of a turn's rows (given in order, oldest first, as
        ``(role, joined)`` pairs) are real content once a cancel is accounted
        for — everything from this index on is a trailing, reply-less input
        row the user was shown nothing for.

        A cancel observed at ``MessageProcessor._step``'s checkpoint discards
        the in-flight response before any reply row is stored (§2.7), leaving
        one or more trailing input rows behind. Every CONSECUTIVE trailing one
        is dropped, not just the last: two replies sent into a closed turn at
        the same moment can each append one before the cancel lands. The loop
        stops at the first non-input row, since a cancel observed after real
        assistant or tool content was already written leaves that content in
        place ('every row it already wrote stays'). A provider call's own
        assistant row is such content even when it is empty and only carries
        that call's tool calls: once a call has returned and its row is
        stored, a later cancel keeps the row and its calls. A joined input row
        (a message sent into the turn while it was working) stops the loop
        too: the cancel strands it unread, but the user sent it into a turn
        they were watching, so it stays visible along with everything before
        it. Dropped only when the turn's own most recent execution actually
        ended cancelled, never on role alone. A subagent's turn is never
        trimmed: its input row is the task its caller handed over, shown as
        such, and stopping it hands nothing back to type again — hiding that
        row would leave a stopped subagent with no transcript at all.

        The one place this rule lives: the thread-expand serializer trims the
        rows it renders with it, and ``TranscriptService.read()`` trims the
        history it hands the model with it, so what the user sees and what the
        model sees cannot drift apart."""
        if latest is None or latest.state != cls.CANCELLED or delegate_type(latest.channel) is not None:
            return len(rows)
        cutoff = len(rows)
        while cutoff > 0 and rows[cutoff - 1] == ("user", False):
            cutoff -= 1
        return cutoff

    @classmethod
    def latest(cls, channel: str, turn_id: int) -> "TurnExecution | None":
        """The most recent execution row for (channel, turn_id) regardless of
        open/closed state — the GET-side counterpart to :meth:`open_turn`'s
        live-row lookup, used to tell whether a turn's trailing, reply-less
        exchange was cancelled (``TurnSerializerService``'s orphan
        filter) without requiring an ``mp`` handle (unlike the service's
        ``latest_for_turn``, this is reachable from a free function)."""
        return (
            cls.filter("channel", channel)
            .filter("turn_id", turn_id)
            .order_by("id DESC")
            .limit(1)
            .first()
        )
