import logging
from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._compaction_config import COMPACTION_FLOOR_CHARS, CompactionConfig
from abilities._result import ToolResult
from contracts.params.compaction_params_bag import CompactionParamsBag
from contracts.params.param_bag import ParamBag
from exceptions import CompactionFailed, ContextLimit

if TYPE_CHECKING:
    from typing import Protocol

    from models.compaction import Compaction
    from models.transcript import Transcript

    class _CompactionParent(Protocol):
        _compaction_kept_rows: int
        compaction_tokens_saved: "int | None"
        turn_id: "int | None"
        fork_view: bool
        provider_id: "int | None"

        class _TranscriptService(Protocol):
            def read(self) -> list["Transcript"]: ...

        transcript_service: _TranscriptService

        class _PromptService(Protocol):
            def previous_messages(self, drop_oldest: int = ...) -> str: ...

        prompt_service: _PromptService

        class _CompactionService(Protocol):
            def get(self) -> "Compaction | None": ...
            def write(self, compacted_up_to_id: int, content: str) -> "Compaction": ...

        compaction_service: _CompactionService

        class _Config(Protocol):
            channel: str
            system_prompt: str
            user_id: int

        config: _Config

logger = logging.getLogger(__name__)


class ThreadCompactionConfig(CompactionConfig):

    @property
    def system_prompt(self) -> str:
        return """You are handing off the current conversation to the next agent. The agent will ONLY have this summary as the source of info regarding the conversation.

Your job is to condense all the info necessary so that the next agent can continue the conversation without the user noticing the swap in agents.

Input:
- `## Previous Summary` — your last memory. Carry it forward; change only what the new turns change. If a previous summary is not present, it means you were the first on the shift.
- `## New Turns` — exchanges since then. Reference only; never reply to them. Do not address the user.

Write one living document with exactly these sections:
- Now — Is there an ongoing discussion or activity? Describe it in 5-20 words per topic.
- Holding — promises you made, things you owe, things they asked you to remember.
- Open — unresolved questions and threads either side said they'd return to. Split this by topic / category.
- Voice — what tone, inside jokes, behavior does the user best respond to? Maximum of 3 observations as bullet list.
- Left-Off — What was the LAST user's message and your response? 1 TERSE summary.

IMPORTANT:
Drop: one-off mentions, resolved loops, social filler, and all plumbing (timestamps).
Redact: any of the sections which do not contain information or the information is stale / closed off.

Rules:
- Older facts compress harder than newer ones.
- State facts; never "we discussed" / "the user asked".
- Losing a recurring fact is failure. Spending more words on the same facts is also failure.
- Output ONLY the document.
- The following agent SHOULD NOT be informed about topics which are fully settled. They should ONLY see what they need to continue upon.
- ONLY keep nuanced information when it's relevant to active topics.
- Before outputting the summary, generate it in your thinking space and collapse that so the final output is most terse version available."""


class ThreadCompaction(Ability[CompactionParamsBag]):
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "thread_compaction"
    PARAMS: ClassVar[type[ParamBag] | None] = CompactionParamsBag


    def get_summary(self) -> str:
        return "Internal-only thread compaction. Never user-invocable."

    def get_examples(self) -> list[str]:
        return [
            "internal: compact conversation history into the living checkpoint",
            "internal: advance the compaction watermark for a channel",
            "internal: summarise previous messages when the context window fills",
            "internal: carry forward continuity memory across turns",
            "internal: replace older turns with a dense memory snapshot",
            "internal: fold the recent transcript tail into the checkpoint",
        ]

    def get_search_tooltip(self) -> str:
        return "internal thread compaction"

    _PARAMETERS: ClassVar[dict[str, object]] = {"type": "object", "properties": {}}

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: CompactionParamsBag) -> ToolResult:
        from controllers.message_processor import MessageProcessor

        mp = cast("_CompactionParent", self.mp)
        channel = mp.config.channel

        prior_row = mp.compaction_service.get()
        prior = (prior_row.content or "").strip() if prior_row is not None else ""

        dropped = 0
        combined, _ = self._fit_compaction_input(mp, prior, dropped)
        if combined is None:
            return ToolResult.ok("")

        while True:
            sub = MessageProcessor.process(
                ThreadCompactionConfig(mp.config.user_id), raw_input=combined,
                metadata={"provider_id": mp.provider_id},
            )
            summary = (sub.result() or "").strip()
            if summary:
                break
            reason = sub.crash_exception
            if not isinstance(reason, ContextLimit):
                raise CompactionFailed(
                    f"thread compaction returned nothing on channel={channel} "
                    f"turn={mp.turn_id} fork={mp.fork_view} — refusing to advance "
                    f"the watermark over an empty checkpoint"
                    + (f" (sub-processor failed: {reason})" if reason is not None else "")
                ) from reason
            dropped += 1
            combined, left = self._fit_compaction_input(mp, prior, dropped)
            if combined is None or left < COMPACTION_FLOOR_CHARS:
                raise CompactionFailed(
                    f"thread compaction could not fit on channel={channel} "
                    f"turn={mp.turn_id} fork={mp.fork_view}: the provider refused "
                    f"the fold for length {dropped} time(s), and only {left} "
                    f"character(s) of transcript were left to fold — under the "
                    f"{COMPACTION_FLOOR_CHARS}-character floor, so the rows are not "
                    f"what overflowed"
                ) from reason
            logger.warning(
                "[thread_compaction] channel=%s turn=%s: provider refused the fold for "
                "length — dropped the oldest row, %s still to fold",
                channel, mp.turn_id, mp._compaction_kept_rows,
            )

        rows_compacted = mp._compaction_kept_rows
        if dropped:
            logger.warning(
                "[thread_compaction] channel=%s turn=%s folded %s row(s): the %s oldest "
                "were dropped unsummarised to fit the fold",
                channel, mp.turn_id, rows_compacted, dropped,
            )

        response = sub.last_response
        read = response.context_tokens if response is not None else None
        if response is not None and read is not None and response.tokens_output is not None:
            wrote = max(0, response.tokens_output - (response.tokens_thinking or 0))
            mp.compaction_tokens_saved = max(0, read - wrote)

        rows = mp.transcript_service.read()
        mp.compaction_service.write(max(cast(int, r.id) for r in rows), summary)
        return ToolResult.ok("Thread compacted.", rows_compacted=rows_compacted)

    @staticmethod
    def _fit_compaction_input(
        parent: "_CompactionParent", prior: str, drop_oldest: int = 0,
    ) -> tuple[str | None, int]:
        total = len(parent.transcript_service.read())
        prev = parent.prompt_service.previous_messages(drop_oldest=drop_oldest)
        if not prev.strip():
            parent._compaction_kept_rows = 0
            return (None, 0)
        combined = prev if not prior else f"## Previous Summary\n\n{prior}\n\n## New Turns\n\n{prev}"
        parent._compaction_kept_rows = total - drop_oldest
        return (combined, len(prev))
