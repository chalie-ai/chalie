"""TurnCompactionService — the turn folds its own steps, in memory only.

A turn that runs many tool calls carries all of them: the act trail renders this
exchange's calls, each with its result, plus the prose and the thinking written
around them. When the context runs out mid-turn, that is the part this pass
folds — the thread's settled history belongs to the thread compactor
(``ThreadCompaction``), which is a different fold of a different thing.

The body sent is the turn's work, laid out for the model to write itself over:
the task it is on, the summary an earlier fold of this same turn left (when
there is one), and this exchange's calls since that fold — one per line,
rendered exactly as the act trail renders them (``tool_call_service.shown``: the
stored result plus any follow-up block or loop-guard steer, which live only for
this exchange). Every part of it is something the turn's own request already
sends, floored the same way: the exchange's calls (``tool_call_service.by_exchange``,
floor at ``mp.uid`` and above the last fold), the turn's input and the messages
joined into the turn (both rendered on its prompt every step). Nothing is
measured, estimated, sized or trimmed — the ceiling is structural.

What the model writes back goes into ``mp.turn_compaction`` and stays there: it
is never a transcript row, never a ``tool_calls`` row, nothing the user can see.
The turn's prompt carries it under ``## Work so far``, and the highest folded
call id (``mp.turn_compacted_call_id``) floors the trail, so the folded calls —
and the interim prose and thinking traces anchored to their rows — leave the
prompt while the summary stands in for them.

Raising is deliberate: the fold erases what it read, so a pass that crashes or
answers with nothing would leave the turn holding no work and no record of it.
Crash beats corrupt.
"""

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
    """Whether the framework made this call rather than the model. Its params carry
    the ``_auto`` marker (the turn-zero memory seed — ``handle_recall`` reads it as
    ``caller='seed'``), which no model-facing parameter ever does.

    Such a call, like the thread compactor's marker, is bookkeeping the turn was
    given and not work it did: the act trail renders it outside the call lines,
    and a fold never folds it. That is what keeps "this exchange has calls of its
    own to fold" true only of a turn that has actually run steps."""
    return '"_auto": true' in call.params


class ExchangeFold(NamedTuple):
    """What one pass over an exchange's calls says about its two fold markers.

    ``every`` is the exchange's calls as read, ``carried`` those the turn's prompt
    still shows, and ``cutoff`` the transcript row everything folded leaves below:
    interim prose and thinking traces anchored at or below it are gone with the
    calls they were written around.
    """

    every: "list[ToolCall]"
    carried: "list[ToolCall]"
    cutoff: int


class TurnCompactionService:
    """Folds the in-flight turn's steps into a first-person summary of the turn."""

    @staticmethod
    def fold(mp: "MessageProcessor") -> ExchangeFold:
        """THE floor of one exchange — the one place the rule is written, read by
        :meth:`foldable_calls` and by ``PromptService.act_trail`` so a fold can
        never send a call the turn's own prompt no longer carries.

        Two floors, each the marker of one kind of fold, in id order:

        * the thread compactor's marker call in this exchange (its name, not a
          copied string) folds the settled history behind a watermark and, in this
          exchange, every call at or below it;
        * ``mp.turn_compacted_call_id`` — the highest call this turn's last turn
          compaction folded, held in memory because that fold writes no row.

        Everything at or below the higher of the two leaves the prompt — the call,
        the interim prose anchored to its row, the thinking traces anchored there —
        and a summary stands in for it: the checkpoint for a thread fold,
        ``mp.turn_compaction`` for a turn fold. The one exception is the turn-zero
        memory seed (``seeded_call``), which no fold replaces and so always stays. Above ``mp.uid`` already:
        ``by_exchange`` floors there, so a prior exchange of the same turn keeps
        its raw trail in the database but never re-enters context."""
        every = mp.tool_call_service.by_exchange()
        markers = [
            cast("int", call.id)
            for call in every
            if call.tool_name == ThreadCompaction.NAME
        ]
        floor = max(markers + [mp.turn_compacted_call_id or 0])

        def kept(call: "ToolCall") -> bool:
            # The framework's seed is this exchange's own recall, and neither fold
            # folds it: a turn fold skips it (``foldable_calls``) and a thread fold
            # folds settled history, never the exchange in flight. So neither takes
            # it out of the prompt — the turn keeps its recall beside the summary.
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
        """This exchange's calls that no fold has replaced yet, in id order — the
        steps the next turn compaction would write over.

        Exactly the calls the turn's prompt still carries (:meth:`fold`), less the
        ones the framework made for the turn (``seeded_call``): a turn whose only
        such call is the turn-zero memory seed has run no step of its own, and the
        ladder folds the THREAD for it rather than summarising a call the model
        never made. The MessageProcessor's ladder asks this same question to decide
        whether there is anything of this turn's left to fold, so the decision and
        the fold can never disagree."""
        return [call for call in TurnCompactionService.fold(mp).carried if not seeded_call(call)]

    @staticmethod
    def capture(mp: "MessageProcessor") -> str:
        """Fold this turn's steps now: send the body to a one-shot sub-processor,
        keep its answer on the turn, and floor everything it folded.

        The summary is written straight onto the turn (``mp.turn_compaction``) and
        the fold's floor above it (``mp.turn_compacted_call_id``), so the trail
        and the next fold both start where this one ended. Raises
        :class:`TurnCompactionFailed` when the answer is empty or the
        sub-processor's turn crashed — a transient provider failure has already
        been through that turn's own resend ladder.
        """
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
        """The fold's request, in the layout the model is asked to write itself over:

            ## Task
            <the turn's latest user message>

            ## Earlier summary
            <the previous fold of this turn — omitted when there is none>

            ## Tool calls
            [tool] params → result

        Each section is a read the turn's own request already makes, so the body
        can only ever be smaller than a request the provider has just accepted.
        """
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
        """The task as the turn holds it now: its own input, or the message most
        recently joined into it — the newer of the two by row id, the order ids
        are handed out in. Both are on the turn's prompt every step, and a turn
        steered mid-flight is working on the steer, not on what opened it."""
        newest = mp.raw_input
        newest_id = mp.uid or 0
        for rows in mp.consumed_joins.values():
            for row in rows:
                if cast("int", row.id) > newest_id:
                    newest_id = cast("int", row.id)
                    newest = row.content
        return newest.replace("\n", " ").strip()
