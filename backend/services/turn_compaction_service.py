from __future__ import annotations

from typing import TYPE_CHECKING, NamedTuple, cast

from abilities.thread_compaction import ThreadCompaction
from abilities.turn_compaction import TurnCompaction

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from models.tool_call import ToolCall

COMPACTIONS = (ThreadCompaction.NAME, TurnCompaction.NAME)


class ExchangeFold(NamedTuple):

    every: "list[ToolCall]"
    carried: "list[ToolCall]"
    cutoff: int


class TurnCompactionService:
    """Finds the in-flight exchange's tool calls that the next turn compaction folds."""

    @staticmethod
    def fold(mp: "MessageProcessor", running: "int | None" = None) -> ExchangeFold:
        every = [
            call for call in mp.tool_call_service.by_exchange()
            if running is None or cast("int", call.id) != running
        ]
        floor = mp.opening_call_id
        start = max(
            (
                cast("int", call.id) for call in every
                if call.tool_name == TurnCompaction.NAME and cast("int", call.id) > floor
            ),
            default=floor + 1,
        )
        carried = sorted(
            (
                call for call in every
                if not floor < cast("int", call.id) < start and call.tool_name != ThreadCompaction.NAME
            ),
            key=lambda call: cast("int", call.id),
        )
        return ExchangeFold(
            every,
            carried,
            max((call.transcript_id for call in every if cast("int", call.id) < start), default=0),
        )

    @staticmethod
    def foldable_calls(mp: "MessageProcessor", running: "int | None" = None) -> "list[ToolCall]":
        carried = [
            call for call in TurnCompactionService.fold(mp, running).carried
            if cast("int", call.id) > mp.opening_call_id
        ]
        if any(call.tool_name != TurnCompaction.NAME for call in carried):
            return carried
        return []
