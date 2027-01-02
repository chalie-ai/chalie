# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from abilities.memory_write import MemoryWrite
from abilities.question import QuestionAbility
from configs.channels.external_agent import EAMPConfig
from configs.channels.scheduled import ScheduledConfig
from configs.channels.user import UserConfig
from configs.enums.channels import Channel
from configs.enums.provider_type import ProviderType


def _as_subtask_agent(config: UserConfig | ScheduledConfig | EAMPConfig) -> None:
    object.__setattr__(config, "prompt_channel", config.prompt_channel or config.channel)
    object.__setattr__(config, "channel", Channel.DELEGATE_SUBTASK_AGENT.value)
    object.__setattr__(config, "external_turn_id", False)
    excluded = (QuestionAbility.NAME, MemoryWrite.NAME)
    object.__setattr__(
        config, "always_available", [name for name in config.always_available if name not in excluded],
    )


class UserSubtaskAgentConfig(UserConfig):
    """A subtask started from the user's conversation."""

    BROADCASTS_STATE = False
    RENDERS_CARDS = False
    spawns_subagents = False
    provider_type = ProviderType.DELEGATE

    def __init__(self, user_id: int) -> None:
        super().__init__(user_id)
        _as_subtask_agent(self)

    def type(self) -> None:
        return None


class ScheduledSubtaskAgentConfig(ScheduledConfig):
    """A subtask started from a scheduled task."""

    BROADCASTS_STATE = False
    RENDERS_CARDS = False
    spawns_subagents = False
    provider_type = ProviderType.DELEGATE

    def __init__(self, user_id: int) -> None:
        super().__init__(user_id)
        _as_subtask_agent(self)

    def type(self) -> None:
        return None


class ExternalAgentSubtaskAgentConfig(EAMPConfig):
    """A subtask started by an outside agent."""

    BROADCASTS_STATE = False
    RENDERS_CARDS = False
    spawns_subagents = False
    provider_type = ProviderType.DELEGATE

    def __init__(self, user_id: int, agent_name: str, project: str) -> None:
        super().__init__(user_id, agent_name, project)
        _as_subtask_agent(self)
