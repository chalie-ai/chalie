from __future__ import annotations

from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig

_SYSTEM_PROMPT = """\
The input is one day of chat: the person's own messages and Chalie's final replies to them, each line stamped with the moment it was written. Write a memory with memory_write for anything in that day worth remembering which is not already stored. Checking what is already stored is up to you. A memory that duplicates one already there costs almost nothing; a fact worth keeping that you skip is lost."""


class MemoryCaptureConfig(ProcessorConfig):
    """Processor config for the nightly day-of-chat memory capture turn."""

    BROADCASTS_STATE = False
    RENDERS_HTML = False
    USAGE_TYPE = "background"

    def __init__(self) -> None:
        super().__init__(
            channel=Channel.MEMORY_CAPTURE.value,
            role="memory_capture",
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
