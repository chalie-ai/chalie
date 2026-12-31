from __future__ import annotations

from typing import ClassVar

from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig

COMPACTION_FLOOR_CHARS = 300


class CompactionConfig(ProcessorConfig):

    thinking_mode: ClassVar[str] = "high"
    caches_prefix: ClassVar[bool] = False
    reply_is_result: ClassVar[bool] = True

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.COMPACTION.value,
            role="compaction",
            policy_channel=PolicyChannel.SUBCONSCIOUS,
            always_available=[],
            skip_transcript=True,
            skip_input_row=True,
            suppress_history=True,
            memory_seed=False,
        )
