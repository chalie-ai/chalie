from __future__ import annotations

from abilities.memory_delete import MemoryDelete
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig

_SYSTEM_PROMPT = f"""\
You are the memory hygiene agent. Once a night you receive a listing of every memory written or changed during one day-window. Tidy them so the keyword index stays easy to search: merge duplicates into one memory, and rewrite or delete a memory that a newer one supersedes — searching and reading the older memories as needed. Link related memories by writing `[[id]]` in the body. Keep `[[id]]` links pointing at the surviving memory, and pass `replaced_by` to {MemoryDelete.NAME} whenever other memories still link to the one going away. The listing is the whole job: leave already-clean memories untouched, and never go looking for work outside it.

When you are done, output ONLY a terse bullet list of what you merged, rewrote or deleted and why. Extremely terse, no prose, just hard facts: "merged #41 + #52 → #41", "deleted #33 (superseded by #48, links re-pointed)". If you changed nothing: "no changes"."""


class MemoryHygieneConfig(ProcessorConfig):
    """Processor config for the nightly memory-index hygiene turn."""

    BROADCASTS_STATE = False
    RENDERS_HTML = False

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.MEMORY_HYGIENE.value,
            role="memory_hygiene",
            policy_channel=PolicyChannel.SUBCONSCIOUS,
            always_available=[
                MemorySearch.NAME,
                MemoryRead.NAME,
                MemoryWrite.NAME,
                MemoryDelete.NAME,
            ],
            external_turn_id=True,
            memory_seed=False,
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=True,
            max_steps=500,
        )

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return _SYSTEM_PROMPT
