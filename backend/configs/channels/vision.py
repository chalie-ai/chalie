# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from configs.enums.channels import Channel
from configs.enums.provider_type import ProviderType
from services.processor_config import ProcessorConfig

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel


class VisionConfig(ProcessorConfig):
    """Single-shot, no-tools. policy_channel inherited from caller."""

    provider_type: ClassVar[ProviderType] = ProviderType.VISION
    caches_prefix: ClassVar[bool] = False
    reply_is_result: ClassVar[bool] = True

    def __init__(self, user_id: int, policy_channel: "PolicyChannel") -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.DELEGATE_VISION.value,
            role="vision",
            policy_channel=policy_channel,
            always_available=[],
            skip_transcript=True,
            skip_input_row=True,
            suppress_history=True,
            memory_seed=False,
        )

    @property
    def system_prompt(self) -> str:
        return """If the user input contains questions or remarks, answer them directly; otherwise return a detailed description of what you see in the image. Be rich in detail — people, vehicles, animals, resemblances, colours, shapes, and any visible text."""
