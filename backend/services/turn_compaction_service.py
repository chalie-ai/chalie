from __future__ import annotations

import logging
from typing import TYPE_CHECKING, NamedTuple, cast

from abilities.thread_compaction import ThreadCompaction
from exceptions import TurnCompactionFailed

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from models.tool_call import ToolCall

logger = logging.getLogger(__name__)


def seeded_call(call: "ToolCall") -> bool:
    return '"_auto": true' in call.params


class ExchangeFold(NamedTuple):
    """What one pass over an exchange's calls says about its two fold markers."""

    every: "list[ToolCall]"
    carried: "list[ToolCall]"
    cutoff: int


class TurnCompactionService:
    """Folds the in-flight turn's steps into a first-person summary of the turn."""

    @staticmethod
    def fold(mp: "MessageProcessor") -> ExchangeFold:
        every = mp.tool_call_service.by_exchange()
        markers = [
            cast("int", call.id)
            for call in every
            if call.tool_name == ThreadCompaction.NAME
        ]
        floor = max(markers + [mp.turn_compacted_call_id or 0])

        def kept(call: "ToolCall") -> bool:
            return cast("int", call.id) > floor or seeded_call(call)

        return ExchangeFold(
            every,
            sorted((c for c in every if kept(c)), key=lambda c: cast("int", c.id)),
            max(
                (c.transcript_id for c in every if not kept(c)),
                default=0,
            ),
        )

    @staticmethod
    def foldable_calls(mp: "MessageProcessor") -> "list[ToolCall]":
        return [call for call in TurnCompactionService.fold(mp).carried if not seeded_call(call)]

    @staticmethod
    def capture(mp: "MessageProcessor") -> str:
        from abilities._turn_compaction_config import TurnCompactionConfig  # noqa: PLC0415
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        calls = TurnCompactionService.foldable_calls(mp)
        body = TurnCompactionService._body(mp, calls)
        logger.info(
            "[turn_compaction] folding %s call(s) of turn %s on channel=%s",
            len(calls), mp.turn_id, mp.channel,
        )
        sub = MessageProcessor.process(
            TurnCompactionConfig(), raw_input=body,
            metadata={"provider_id": mp.provider_id},
        )
        summary = (sub.result() or "").strip()
        if not summary:
            reason = sub.crash_exception
            raise TurnCompactionFailed(
                f"turn compaction returned nothing for turn {mp.turn_id} "
                f"channel={mp.channel} — refusing to fold {len(calls)} step(s) "
                f"into an empty summary"
                + (f" (sub-processor failed: {reason})" if reason is not None else "")
            ) from reason
        mp.turn_compaction = summary
        mp.turn_compacted_call_id = max(
            (cast("int", call.id) for call in calls),
            default=mp.turn_compacted_call_id or 0,
        )
        return summary

    @staticmethod
    def _body(mp: "MessageProcessor", calls: "list[ToolCall]") -> str:
        sections = [f"## Task\n{TurnCompactionService._task(mp)}"]
        earlier = mp.turn_compaction.strip()
        if earlier:
            sections.append(f"## Earlier summary\n{earlier}")
        sections.append("## Tool calls\n" + "\n".join(
            f"[{call.tool_name}] {call.params} → {mp.tool_call_service.shown(call) or ''}"
            for call in calls
        ))
        return "\n\n".join(sections)

    @staticmethod
    def _task(mp: "MessageProcessor") -> str:
        newest = mp.raw_input
        newest_id = mp.uid or 0
        for rows in mp.consumed_joins.values():
            for row in rows:
                if cast("int", row.id) > newest_id:
                    newest_id = cast("int", row.id)
                    newest = row.content
        return newest.replace("\n", " ").strip()
