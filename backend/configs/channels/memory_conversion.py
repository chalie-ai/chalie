from __future__ import annotations

from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig

_SYSTEM_PROMPT = f"""\
These are records from Chalie's old memory. Rewrite what is still worth knowing as memories with {MemoryWrite.NAME}, research findings included. Use each record's date. Reply with one line when the batch is done."""


class MemoryConversionConfig(ProcessorConfig):
    """Processor config for the one-time first-boot memory conversion turn."""

    BROADCASTS_STATE = False
    RENDERS_HTML = False

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.MEMORY_CONVERSION.value,
            role="memory_conversion",
            policy_channel=PolicyChannel.SUBCONSCIOUS,
            always_available=[
                MemorySearch.NAME,
                MemoryRead.NAME,
                MemoryWrite.NAME,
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
