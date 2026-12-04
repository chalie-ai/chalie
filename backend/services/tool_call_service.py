# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""ToolCallService — read/write the ``tool_calls`` trail for one ACT loop and
emit its single live WS frame.

A tool call anchors to the assistant row of the provider call that made it
(``transcript_id``, resolved off ``self.mp`` — never a parameter), falling back
to the turn's input row before any such row exists; its turn is derived by
joining ``transcript`` on (channel, turn_id) inside ``ToolCall.by_turn``, so
``tool_calls`` carries no turn_id/channel column of its own. Every write
emits the row's live frame (``ToolCall.to_json`` — ``params`` ride it, the
result does not) gated by ``self.mp.push_websocket`` and silenced
outright for the turn-zero memory seed and the plan read back after a
compaction; a terminal one is followed by
the turn's ``updated`` refetch poke. A delegate tool's frame also names the
child turn it spawned, read off that turn's input row.

``tool_calls.result`` holds the bare tool result. The text the calling model
is shown may carry more — a follow-up block, a loop-guard steer — and that
text lives only on this instance (:meth:`shown`), which lives exactly as long
as one exchange: it is shown on every later step of that exchange and never
stored, so no later reader (the interface, a turn compaction, a later turn) ever
sees it.
"""

from __future__ import annotations

import json
import logging
from typing import TYPE_CHECKING, cast

from abilities._registry import AbilityRegistry
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.turn_signal import TurnSignal
from services.time_utils import utc_now

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)


class ToolCallService:
    """CRUD + emission for ``tool_calls``, keyed off ``self.mp``."""

    def __init__(self, mp: "MessageProcessor") -> None:
        self.mp = mp
        # Row id → the text the model was shown, kept only where it differs
        # from the stored bare result.
        self._shown: dict[int, str] = {}

    def start(
        self, tool_name: str, params: dict[str, object], summary: "str | None" = None
    ) -> "int | None":
        """Open a row (state=STARTED) the instant a call begins executing,
        emit the live frame, and return the new row's id; :meth:`finish`
        writes the terminal state when the call returns. Skips (returns None)
        with no anchor row to attach to — a delegate with no input row has
        nothing to record against. A write failure logs and yields None, and
        the turn continues unrecorded."""
        transcript_id = self._transcript_id()
        if transcript_id is None:
            logger.debug("[ToolCallService.start] skipping (no transcript_id): tool=%s", tool_name)
            return None
        try:
            call = ToolCall(
                transcript_id=transcript_id,
                tool_name=tool_name,
                params=json.dumps(params),
                result="",
                summary=summary or "",
                created_at=utc_now().isoformat(),
                ended_at=None,
                state=ToolCall.STARTED,
            ).save()
        except Exception as exc:
            logger.warning(
                "[ToolCallService.start] write failed (non-fatal): tool=%s transcript=%s: %s",
                tool_name, transcript_id, exc,
            )
            return None
        self._emit(call)
        # tool_calls PK is INTEGER autoincrement; the str arm of Model.id
        # exists only for TEXT-UUID models (episodes).
        return cast("int | None", call.id)

    def finish(self, call_id: "int | None", result: str, state: str, shown: "str | None" = None) -> None:
        """Write the terminal ``result``/``state`` onto a row :meth:`start`
        opened, stamp ``ended_at``, and emit the terminal frame. ``shown`` is
        the text the model sees in place of ``result`` for the rest of this
        exchange (see :meth:`shown`); it is never stored. No-op when
        ``call_id`` is None (the call was never recorded — no anchor). A
        write failure logs and is non-fatal."""
        if call_id is None:
            return
        try:
            call = ToolCall.filter("id", call_id).first()
            if call is None:
                return
            call.result = result
            call.state = state
            call.ended_at = utc_now().isoformat()
            call.save()
        except Exception as exc:
            logger.warning(
                "[ToolCallService.finish] write failed (non-fatal): call=%s: %s", call_id, exc,
            )
            return
        self._keep_shown(call_id, result, shown)
        call.delegate = self._spawned(call)
        self._emit(call)

    def reemit(self, call_id: "int | None") -> None:
        """Emit the frame of a call :meth:`start` opened again, unchanged in
        state — a delegate announcing its child turn once that turn's input row
        exists, so a live pill can be followed before the call finishes. No-op
        when ``call_id`` is None (the call was never recorded — no anchor) or no
        child turn was found (nothing new to announce). A vanished row or a
        failed read logs and is non-fatal: the delegate's answer must not be
        lost to its announcement."""
        if call_id is None:
            return
        try:
            call = ToolCall.filter("id", call_id).first()
        except Exception as exc:
            logger.warning("[ToolCallService.reemit] read failed (non-fatal): call=%s: %s", call_id, exc)
            return
        if call is None:
            logger.warning("[ToolCallService.reemit] row vanished while its delegate ran: call=%s", call_id)
            return
        call.delegate = self._spawned(call)
        if call.delegate is None:
            return
        self._emit(call)

    def record(
        self,
        tool_name: str,
        params: dict[str, object],
        result: str,
        state: str = ToolCall.DONE,
        summary: "str | None" = None,
        emit: bool = True,
        shown: "str | None" = None,
    ) -> None:
        """One-shot terminal row for an outcome that never enters live
        execution (a denied/pre-validation-failed call, an unknown tool, or
        the turn-zero memory seed): written whole with its terminal ``state``
        and ``ended_at`` set. ``emit=False`` persists the audit row without a
        WS frame — an unknown tool must still land on the trail but fires no
        live pill. ``shown`` is as for :meth:`finish`. A write failure logs
        and is non-fatal. Skips silently with no anchor row."""
        transcript_id = self._transcript_id()
        if transcript_id is None:
            logger.debug("[ToolCallService.record] skipping (no transcript_id): tool=%s", tool_name)
            return
        try:
            now = utc_now().isoformat()
            call = ToolCall(
                transcript_id=transcript_id,
                tool_name=tool_name,
                params=json.dumps(params),
                result=result,
                summary=summary or "",
                created_at=now,
                ended_at=now,
                state=state,
            ).save()
        except Exception as exc:
            logger.warning(
                "[ToolCallService.record] write failed (non-fatal): tool=%s transcript=%s: %s",
                tool_name, transcript_id, exc,
            )
            return
        self._keep_shown(cast(int, call.id), result, shown)
        if emit:
            self._emit(call)

    def shown(self, call: ToolCall) -> str:
        """The text the model sees for *call* on its act trail: what this
        exchange's dispatch showed it when that differs from the stored bare
        result, else the stored result. A row this instance did not write — a
        row from before results were stored bare included — reads as
        stored."""
        return self._shown.get(cast(int, call.id), call.result)

    def _keep_shown(self, call_id: int, result: str, shown: "str | None") -> None:
        """Hold *shown* for :meth:`shown` when it differs from the stored
        *result*."""
        if shown is not None and shown != result:
            self._shown[call_id] = shown

    def by_turn(self) -> "list[ToolCall]":
        """Every tool call of the current turn, derived by joining
        ``transcript`` on (channel, turn_id) — a turn's calls span its opening
        exchange and every reply forked into it, each its own input row under
        one turn_id."""
        return ToolCall.by_turn(self.mp.channel, self.mp.turn_id)

    def by_exchange(self) -> "list[ToolCall]":
        """The current exchange's tool calls — those of this MP recursion
        instance, floored at its input row (``self.mp.uid``) so a reply
        sharing the turn never re-loads a prior exchange's raw trail into
        context. Falls back to :meth:`by_turn` when this turn has no
        input row (``skip_input_row`` channels): they never fork, so the turn
        and the exchange coincide."""
        if self.mp.uid is None:
            return self.by_turn()
        return ToolCall.by_exchange(self.mp.channel, self.mp.turn_id, self.mp.uid)

    def by_transcript(self) -> "list[ToolCall]":
        """Every tool call anchored to the current anchor row alone — the
        narrow single-anchor read. Empty with no anchor row."""
        transcript_id = self._transcript_id()
        if transcript_id is None:
            return []
        return ToolCall.by_transcript(transcript_id)

    def _transcript_id(self) -> "int | None":
        """The row this call anchors to: the current provider call's assistant
        row, falling back to the turn's own input row before one exists."""
        current = self.mp.current_transcript_id
        return cast("int | None", current) if current is not None else self.mp.uid

    def _spawned(self, call: ToolCall) -> "dict[str, object] | None":
        """The child turn ``call`` spawned, read off that turn's input row. Only
        a watchable delegate's call can have one, so no other call pays for the
        lookup. A failed lookup logs and yields None: the frame still goes out,
        only without its link to the child."""
        if not AbilityRegistry.is_watchable_delegate(call.tool_name):
            return None
        call_id = cast("int", call.id)
        try:
            return Transcript.delegate_turns({call_id: (call.created_at, call.ended_at)}).get(call_id)
        except Exception as exc:
            logger.warning("[ToolCallService._spawned] child-turn lookup failed (non-fatal): call=%s: %s", call_id, exc)
            return None

    def _emit(self, call: ToolCall) -> None:
        """The sole tool-frame emitter. Silenced outright while the turn-zero
        seed phase runs (``mp.seeding_turn_zero``) or the plan is read
        back after a compaction — the framework's own calls must never
        surface a live pill; the broadcast-state gate itself lives in
        ``mp.push_websocket``. Sets the transient envelope (``type``/``turn_id``)
        on the row before pushing; ``delegate`` is set by the callers that may
        follow a child turn's opening (:meth:`reemit`, :meth:`finish`).
        ``Websocket.broadcast`` turns the row into its frame with
        ``ToolCall.to_json`` and sends it to the connected clients.

        A terminal frame is followed by ``updated``: the turn's block carries
        every call from the moment it starts, and only ``updated`` makes a
        surface refetch it — without the poke a call that was still running at
        the last refetch keeps its in-flight state there until the next reply
        row lands. A ``started`` frame sends none: a running call is the live
        pill's to show."""
        if self.mp.seeding_turn_zero:
            return
        config_type = self.mp.config.type()
        call.type = config_type.value if config_type is not None else ""
        call.turn_id = self.mp.turn_id
        self.mp.push_websocket(call)
        if call.state != ToolCall.STARTED:
            self.mp.push_websocket(TurnSignal.updated(self.mp))
