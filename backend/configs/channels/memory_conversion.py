from __future__ import annotations

from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig

_SYSTEM_PROMPT = """\
These are records from Chalie's old memory. Rewrite what is still worth knowing as memories with memory_write, research findings included. Use each record's date. Reply with one line when the batch is done."""


class MemoryConversionConfig(ProcessorConfig):
    """One-time first-boot pass rewriting the old memory store into the memories
    index, on a background loop of its own channel.

    ``suppress_history=True`` makes each batch a one-shot: the records in hand
    are all the turn sees, and no earlier batch is re-read. The role is distinct
    ("memory_conversion") so the FORK history read does not exclude it alongside
    the "memory" role, and ``memory_seed=False`` stops the turn seeding recall of
    the very store it is converting.
    """

    # Re-declared, not inherited: background posture is a
    # deliberate declaration, never an accident of the base class.
    BROADCASTS_STATE = False
    RENDERS_HTML = False
    USAGE_TYPE = "background"

    def __init__(self) -> None:
        super().__init__(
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
        return _SYSTEM_PROMPT
