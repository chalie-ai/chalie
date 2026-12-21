import logging
from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._compaction_config import COMPACTION_FLOOR_CHARS, CompactionConfig
from abilities._result import ToolResult
from contracts.params.compaction_params_bag import CompactionParamsBag
from contracts.params.param_bag import ParamBag
from exceptions import CompactionFailed, ContextLimit

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from models.tool_call import ToolCall

logger = logging.getLogger(__name__)

TURN_COMPACTION_RESULT = (
    "## Turn Compaction\n"
    "Your previous turn got compacted, below is the summary of the work you have performed so far "
    "and what is pending. Do not repeat steps that you have already performed if the below summary "
    "is enough to move forward.\n\n"
    "### What got compacted\n"
    "{summary}"
)


class TurnCompactionConfig(CompactionConfig):
    """Summarizes a turn's tool calls so the turn can continue in a smaller context."""

    @property
    def system_prompt(self) -> str:
        return """You are summarizing a list of tool calls to hand-over to the next agent. This will be the only context they will have about these tool calls.

Create a list of what has; worked or failed.
For the failed ONLY explain briefly why.

Critical: This will be the only context they get, so keep commands, ids, dates, names, paths, values & other pointers and/or references verbatim.
Never write a number the tool output did not print; do not count things yourself.

Group similar tool calls into single line(s), examples;
- Read & updated <path> with the new function X, committed and pushed under <commit_id>
- Tried accessing <url> 3 times and all 3 attempts were blocked by captcha
- Created a file at <path> containing a python class for tracking requests

An error inside a call that otherwise succeeded (a failing command in a script, a warning in a build) goes under ##Failed too.

Your output must produce 2 terse lists with the headings; ##Done, ##Failed

Your job is strictly to summarize and your grade will be based on how efficiently you can retain context in the shortest output possible. You may not alter, fabricate or skip tool calls."""


class TurnCompaction(Ability[CompactionParamsBag]):
    """Folds the in-flight turn's tool calls into one summary; only the MessageProcessor dispatches it."""

    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "turn_compaction"
    PARAMS: ClassVar[type[ParamBag] | None] = CompactionParamsBag

    _PARAMETERS: ClassVar[dict[str, object]] = {"type": "object", "properties": {}}

    def get_summary(self) -> str:
        return "Internal-only turn compaction. Never user-invocable."

    def get_examples(self) -> list[str]:
        return [
            "internal: fold the turn's tool calls into one summary between steps",
            "internal: summarize what worked and what failed so far in this turn",
        ]

    def get_search_tooltip(self) -> str:
        return "internal turn compaction"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: CompactionParamsBag) -> ToolResult:
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415
        from services.turn_compaction_service import TurnCompactionService  # noqa: PLC0415

        mp = cast("MessageProcessor", self.mp)
        calls = TurnCompactionService.foldable_calls(mp, running=self.tool_call_id)
        folding = list(calls)
        dropped = 0
        logger.info(
            "[turn_compaction] folding %s call(s) of turn %s on channel=%s",
            len(calls), mp.turn_id, mp.channel,
        )
        while True:
            sub = MessageProcessor.process(
                TurnCompactionConfig(mp.config.user_id),
                raw_input=self._body(mp, folding),
                metadata={"provider_id": mp.provider_id},
            )
            summary = (sub.result() or "").strip()
            if summary:
                break
            reason = sub.crash_exception
            if not isinstance(reason, ContextLimit):
                raise CompactionFailed(
                    f"turn compaction returned nothing for turn {mp.turn_id} "
                    f"channel={mp.channel} — refusing to fold {len(calls)} step(s) "
                    f"into an empty summary"
                    + (f" (sub-processor failed: {reason})" if reason is not None else "")
                ) from reason
            carried = folding[:1] if folding and folding[0].tool_name == self.NAME else []
            folding = carried + folding[len(carried) + 1:]
            dropped += 1
            left = len(self._lines(mp, folding[len(carried):]))
            if left < COMPACTION_FLOOR_CHARS:
                raise CompactionFailed(
                    f"turn compaction could not fit for turn {mp.turn_id} "
                    f"channel={mp.channel}: the provider refused the fold for length "
                    f"{dropped} time(s), and only {left} character(s) of the "
                    f"{len(calls)} step(s) were left to fold — under the "
                    f"{COMPACTION_FLOOR_CHARS}-character floor, so the calls are not "
                    f"what overflowed"
                ) from reason
            logger.warning(
                "[turn_compaction] turn %s: provider refused the fold for length — "
                "dropped the oldest call, %s of %s still to fold",
                mp.turn_id, len(folding), len(calls),
            )
        if dropped:
            logger.warning(
                "[turn_compaction] turn %s folded %s of its %s call(s): the %s oldest "
                "left the turn unsummarised to fit the fold",
                mp.turn_id, len(folding), len(calls), dropped,
            )
        return ToolResult.ok(TURN_COMPACTION_RESULT.format(summary=summary), folded=len(folding))

    @staticmethod
    def _lines(mp: "MessageProcessor", calls: "list[ToolCall]") -> str:
        return "\n".join(
            f"[{call.tool_name}] {call.params} → {mp.tool_call_service.shown(call) or ''}"
            for call in calls
        )

    @staticmethod
    def _body(mp: "MessageProcessor", calls: "list[ToolCall]") -> str:
        return "## Tool calls\n" + TurnCompaction._lines(mp, calls)
