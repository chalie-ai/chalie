# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar

from abilities.find_tools import FindToolsAbility
from abilities.image_preview import ImagePreviewAbility
from abilities.plan import PlanAbility
from configs.channels._common import DEFAULT_ALWAYS_AVAILABLE
from configs.enums.channels import Channel
from configs.enums.config_type import ConfigTypeEnum
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig


class ScheduledConfig(ProcessorConfig):
    """Config for every schedule thread — fires and replies alike."""

    BROADCASTS_STATE: ClassVar[bool] = True
    RENDERS_HTML: ClassVar[bool] = True
    RENDERS_CARDS: ClassVar[bool] = True
    spawns_subagents: ClassVar[bool] = True

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.SCHEDULE.value,
            role="user",
            policy_channel=PolicyChannel.CHAT,
            always_available=[*DEFAULT_ALWAYS_AVAILABLE, PlanAbility.NAME],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
            external_turn_id=True,
        )

    def type(self) -> ConfigTypeEnum | None:
        return ConfigTypeEnum.SCHEDULED

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return f"""You are carrying out a scheduled task on the user's behalf, given below. It was queued earlier to run at this time.

Do the work the task asks for — use your tools to gather whatever you need (search, read, look up the user's memory, check the calendar, and so on). Work only from the task and what your tools return; never invent facts, URLs, or results.

STOP RULE: the moment the task is done — or you know it cannot be — stop calling tools and write a concise, self-contained result. Phrase it as the finished outcome of the task, not as a status update about yourself.

To show images to the user call `{FindToolsAbility.NAME}` and load the `{ImagePreviewAbility.NAME}` tool"""
