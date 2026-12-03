"""TurnHandoverService — the turn's own hand-over, captured before compaction.

Compaction erases the in-flight turn's act trail: the marker ``tool_calls`` row
records unconditionally and the trail render drops every call at or below it, so
the tool work, thinking and interim prose of the turn that triggered compaction
vanish with nothing left in their place. ``chat_history_compactor`` cannot fill
that gap — it reads ``transcript_service.read()``, which floors every turn at its
``settle0`` and therefore skips the in-flight turn entirely.

This pass owns exactly that gap. It asks the model to write itself a first-person
hand-over, and the body it sends is assembled ONLY from reads the turn's own
request has already made, with the same floors and ceilings: this thread's rows
of the turn's history view (``transcript_service.read()`` — compaction watermark
floor, ``mp.uid`` ceiling), this exchange's interim prose (``exchange_assistant_rows()`` — floored
at ``mp.uid``), this exchange's tool calls (``tool_call_service.by_exchange()``,
each rendered as the model was shown it — its follow-up nudge included, which is
never stored), and the two in-memory fragments the turn's prompt already renders
— the turn's input and the hand-over an earlier compaction in this turn left.
Assembled that way the body is a subset of a request the provider has already
accepted, by construction: nothing sizes it, nothing trims it, no length is ever
estimated. The turn-wide reads (``transcript_service.turn_rows()``,
``tool_call_service.by_turn()``) are deliberately NOT used: unfloored by the
watermark and unbounded by the exchange, they gathered every row and every call
of the whole turn, so the hand-over was a superset of the turn's own request and
the provider refused it. Work from before an earlier compaction in the same
exchange is not read again: that compaction's hand-over already carries it, and
re-reading it would grow the request with every compaction.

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
        """Build the hand-over request body — a subset of an accepted request.

        Every part of the body comes off a read the turn's own request already
        made, with the same floor and ceiling that read applies on the turn, so
        the hand-over can only ever be smaller than a request the provider has
        just accepted:

        * ``transcript_service.read()``, kept to this thread's rows — the turn's
          history view, floored at the compaction watermark and capped below
          ``mp.uid``: rows its ``## Previous Messages`` block renders;
        * ``transcript_service.exchange_assistant_rows()`` — this exchange's
          interim prose, floored at ``mp.uid``: the lines its act trail renders
          between calls;
        * ``tool_call_service.by_exchange()`` — this exchange's calls only, each
          rendered line-for-line as the trail renders it, so an earlier exchange
          of the same turn never rides along with its raw trail;
        * ``mp.raw_input`` and ``mp.turn_handover`` — the turn's input and the
          hand-over an earlier compaction in this turn left, both rendered on
          the turn's own prompt every step and never erased by compaction.

        No size is measured and nothing is trimmed to fit: the ceiling is
        structural. Returns None only when there is nothing at all to hand over.

        The in-turn compaction marker still floors what is read, exactly as the
        act trail floors it: this exchange's rows at or below the row the last
        marker anchors to, and calls at or below the marker itself, are dropped —
        that work is carried by the checkpoint and by the hand-over above. The
        marker call itself is skipped: its result is bookkeeping, not turn work.
        """
        from abilities.chat_history_compactor import ChatHistoryCompactor  # noqa: PLC0415

        calls = mp.tool_call_service.by_exchange()
        markers = [call for call in calls if call.tool_name == ChatHistoryCompactor.NAME]
        last_compaction = max((cast("int", call.id) for call in markers), default=0)
        cutoff = max((call.transcript_id for call in markers), default=0)

        lines: list[str] = []
        for label, text in (("input", mp.raw_input), ("handover", mp.turn_handover)):
            carried = text.replace("\n", " ").strip()
            if carried:
                lines.append(f"{label}: {carried}")

        emitted: set[int] = set()
        rows = [
            # Only this thread's rows: on the MAIN view the history read is every
            # turn on the channel, which is the history compactor's to fold, not
            # this turn's work to hand over.
            *[
                row for row in mp.transcript_service.read()
                if row.turn_id == mp.history_turn_id
            ],
            # The history read stops below ``mp.uid``, so this exchange's prose
            # comes from the trail's own read — floored at ``mp.uid`` and, past
            # an in-turn compaction, at the marker.
            *[
                row for row in mp.transcript_service.exchange_assistant_rows()
                if cast("int", row.id) > cutoff
            ],
        ]
        for row in rows:
            row_id = cast("int", row.id)
            if row_id in emitted:  # a turn with no input row sits on both reads
                continue
            emitted.add(row_id)
            fields = row.to_dict()
            content = cast("str", fields.get("content") or "").replace("\n", " ").strip()
            if content:
                lines.append(f"{cast('str', fields.get('role') or 'unknown')}: {content}")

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
