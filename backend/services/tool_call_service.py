# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import json
import logging
from typing import TYPE_CHECKING, cast

from abilities._registry import AbilityRegistry
from abilities._result import swap_result
from abilities.vision import looked_at_video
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
        self._shown: dict[int, str] = {}

    def start(
        self, tool_name: str, params: dict[str, object], summary: "str | None" = None
    ) -> "int | None":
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
                video=int(looked_at_video(tool_name, params)),
            ).save()
        except Exception as exc:
            logger.warning(
                "[ToolCallService.start] write failed (non-fatal): tool=%s transcript=%s: %s",
                tool_name, transcript_id, exc,
            )
            return None
        self._emit(call)
        return cast("int | None", call.id)

    def finish(
        self, call_id: "int | None", result: str, state: str, shown: "str | None" = None,
        card: "str | None" = None,
    ) -> None:
        if call_id is None:
            return
        try:
            call = ToolCall.filter("id", call_id).first()
            if call is None:
                return
            call.result = result
            call.state = state
            call.card = card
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
                video=int(looked_at_video(tool_name, params)),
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
        return self._shown.get(cast(int, call.id), call.result)

    def fail(self, call_id: int, replacement: str) -> str:
        call = ToolCall.filter("id", call_id).first()
        if call is None:
            raise LookupError(f"tool call {call_id} not found")
        original = self.shown(call)
        self._store_failed(call, replacement)
        self._shown[call_id] = replacement
        self._emit(call)
        for outer in self.by_exchange():
            corrected = swap_result(outer.result, original, replacement)
            if corrected != outer.result:
                outer.result = corrected
                outer.save()
                self._emit(outer)
        return original

    @staticmethod
    def _store_failed(call: ToolCall, replacement: str) -> None:
        call.result = replacement
        call.state = ToolCall.ERROR
        call.card = None
        call.ended_at = utc_now().isoformat()
        call.save()

    def mark_oversized(self, original: str, replacement: str) -> bool:
        for call in reversed(self.by_exchange()):
            if self._shown.get(cast(int, call.id), call.result) != original:
                continue
            try:
                self._store_failed(call, replacement)
            except Exception as exc:  # noqa: BLE001
                logger.warning(
                    "[ToolCallService.mark_oversized] write failed (non-fatal): call=%s: %s",
                    call.id, exc,
                )
                return False
            self._shown[cast(int, call.id)] = replacement
            self._emit(call)
            return True
        return False

    def _keep_shown(self, call_id: int, result: str, shown: "str | None") -> None:
        if shown is not None and shown != result:
            self._shown[call_id] = shown

    def by_turn(self) -> "list[ToolCall]":
        return ToolCall.by_turn(self.mp.channel, self.mp.turn_id)

    def by_exchange(self) -> "list[ToolCall]":
        if self.mp.uid is None:
            return self.by_turn()
        return ToolCall.by_exchange(self.mp.channel, self.mp.turn_id, self.mp.uid)

    def by_transcript(self) -> "list[ToolCall]":
        transcript_id = self._transcript_id()
        if transcript_id is None:
            return []
        return ToolCall.by_transcript(transcript_id)

    def _transcript_id(self) -> "int | None":
        current = self.mp.current_transcript_id
        return cast("int | None", current) if current is not None else self.mp.uid

    def _spawned(self, call: ToolCall) -> "dict[str, object] | None":
        if not AbilityRegistry.is_watchable_delegate(call.tool_name):
            return None
        call_id = cast("int", call.id)
        try:
            return Transcript.delegate_turns({call_id: (call.created_at, call.ended_at)}).get(call_id)
        except Exception as exc:
            logger.warning("[ToolCallService._spawned] child-turn lookup failed (non-fatal): call=%s: %s", call_id, exc)
            return None

    def _emit(self, call: ToolCall) -> None:
        if self.mp.seeding_turn_zero:
            return
        config_type = self.mp.config.type()
        call.type = config_type.value if config_type is not None else ""
        call.turn_id = self.mp.turn_id
        self.mp.push_websocket(call)
        if call.state != ToolCall.STARTED:
            self.mp.push_websocket(TurnSignal.updated(self.mp))
