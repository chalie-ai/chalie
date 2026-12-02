"""TurnHandoverService — the turn's own hand-over, captured before compaction.

Compaction erases the in-flight turn's act trail: the marker ``tool_calls`` row
records unconditionally and the trail render drops every call at or below it, so
the tool work, thinking and interim prose of the turn that triggered compaction
vanish with nothing left in their place. ``chat_history_compactor`` cannot fill
that gap — it reads ``transcript_service.read()``, which floors every turn at its
``settle0`` and therefore skips the in-flight turn entirely.

This pass owns exactly that gap. It reads the turn currently in flight — its
input rows, the hand-over an earlier compaction in this turn left, and the
transcript rows and tool calls written since that compaction, each call's result
as the model was shown it (its follow-up nudge included, which is never stored)
— and asks the model to write itself a first-person hand-over. Work from before
an earlier compaction is not read again: that compaction's hand-over already
carries it, and re-reading it would grow the request with every compaction.

Never raises and never returns empty: any failure, and any empty model output,
falls back to a pointer at the last input row so the erasure is never left
standing alone.
"""

from __future__ import annotations

import logging
from typing import TYPE_CHECKING, cast

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)


class TurnHandoverService:
    """Captures the in-flight turn's hand-over immediately before compaction."""

    @staticmethod
    def capture(mp: "MessageProcessor") -> str:
        """The turn's hand-over, or the fallback pointer. Never raises, never empty.

        The caller writes the returned text before the compaction marker lands —
        the erasure must never happen with nothing written in its place.
        """
        from abilities._turn_handover_config import TurnHandoverConfig  # noqa: PLC0415
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        try:
            body = TurnHandoverService._fit(mp)
            if body is None:
                logger.warning(
                    "[turn_handover] nothing to hand over on channel=%s turn=%s",
                    mp.channel, mp.turn_id,
                )
            else:
                handover = (MessageProcessor.process(
                    TurnHandoverConfig(), raw_input=body,
                    metadata={"provider_id": mp.provider_id},
                ).result() or "").strip()
                if handover:
                    return handover
                logger.warning(
                    "[turn_handover] empty hand-over on channel=%s turn=%s",
                    mp.channel, mp.turn_id,
                )
        except Exception:
            logger.exception(
                "[turn_handover] capture failed on channel=%s turn=%s",
                mp.channel, mp.turn_id,
            )
        return TurnHandoverService._fallback(mp)

    @staticmethod
    def _fit(mp: "MessageProcessor") -> str | None:
        """Build the hand-over request body.

        The body is the in-flight turn's transcript rows followed by each of
        its tool calls' results as the model was shown them, floored at the
        turn's last ``chat_history_compactor`` marker the way the act trail is:
        calls at or below it, and assistant and hand-over rows at or below the
        row it anchors to, are dropped. The hand-over that compaction left is
        written after that row, so it stays and carries the earlier work. Input rows
        (the task and any message joined into the turn) always stay. What is
        left is what the model has been carrying since that compaction, minus
        the system prompt and history. Returns None when the turn has nothing
        to hand over.

        The marker itself is skipped: its result is bookkeeping, not turn
        work. Memory-step input rows (``role='memory'``) are skipped for the
        same reason — plumbing, not turn content.
        """
        from abilities.chat_history_compactor import ChatHistoryCompactor  # noqa: PLC0415

        calls = mp.tool_call_service.by_turn()
        markers = [call for call in calls if call.tool_name == ChatHistoryCompactor.NAME]
        last_compaction = max((cast("int", call.id) for call in markers), default=0)
        cutoff = max((call.transcript_id for call in markers), default=0)

        lines: list[str] = []
        for row in mp.transcript_service.turn_rows():
            fields = row.to_dict()
            role = cast("str", fields.get("role") or "unknown")
            if role == "memory":
                continue
            if role in ("assistant", "compaction") and cast("int", row.id) <= cutoff:
                continue
            content = cast("str", fields.get("content") or "").replace("\n", " ").strip()
            if content:
                lines.append(f"{role}: {content}")

        tools = [
            f"[{call.tool_name}] {call.params} → {mp.tool_call_service.shown(call) or ''}"
            for call in calls
            if call.tool_name != ChatHistoryCompactor.NAME and cast("int", call.id) > last_compaction
        ]
        if not lines and not tools:
            return None

        return "\n".join(lines + tools)

    @staticmethod
    def _fallback(mp: "MessageProcessor") -> str:
        """A pointer at the last input row, for when the hand-over pass yields nothing.

        Anchored on the newest row in the channel that is neither ``assistant``
        nor ``compaction`` — never ``role='user'``, which is only one of the many
        input roles a channel can carry (a scheduled turn's input row is one).
        Defensive throughout: this is the path taken when something already
        failed, so it must not fail in turn.
        """
        from models.transcript import Transcript  # noqa: PLC0415

        last = ""
        try:
            row = (
                Transcript.filter("channel", mp.channel)
                .filter("role", "assistant", "!=")
                .filter("role", "compaction", "!=")
                .filter("role", "memory", "!=")
                .order_by("id DESC")
                .first()
            )
            if row is not None:
                last = cast("str", row.to_dict().get("content") or "").strip()
        except Exception:
            logger.exception("[turn_handover] fallback anchor lookup failed")
        return (
            f'You are continuing a session where the last user message was "{last}". '
            "Your session got cut-off. Use memory and other tools to pick up where you left off."
        )
