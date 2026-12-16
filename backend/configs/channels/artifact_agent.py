# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING

from abilities._delegate import call_params
from configs.channels.code_agent import CodeAgentConfig
from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from models.tool_call import ToolCall
from services.agent_service import AgentService
from services.artifact_service import ArtifactService

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel


class ArtifactAgentConfig(CodeAgentConfig):
    """The coding agent confined to one artifact file, whose path it reads back
    from the tool call that spawned it."""

    def __init__(self, user_id: int, policy_channel: "PolicyChannel") -> None:
        super().__init__(
            user_id,
            policy_channel,
            channel=Channel.DELEGATE_ARTIFACT_AGENT.value,
            role="artifact_agent",
        )
        object.__setattr__(self, "prompt_channel", Channel.DELEGATE_ARTIFACT_AGENT.value)

    @property
    def system_prompt(self) -> str:
        path = self._artifact_path()
        return (
            f"{super().system_prompt}\n\n"
            f"You may ONLY modify the artifact file located at {path}\n"
            f"The artifact must be self-contained in the single file `{path}`. "
            "You may however use libraries, and other resources that are publicly available via their official CDNs "
            "if they reduce the amount of code you need to develop.\n"
            "The artifact needs to be responsive."
        )

    def _artifact_path(self) -> str:
        agent = AgentService.of_channel(self.channel)
        if agent is None:
            raise RuntimeError(f"the artifact subagent on channel {self.channel} has no agent row")
        call_id = AgentService.spawn_call_id(agent)
        if call_id is None:
            raise RuntimeError(f"the artifact subagent on channel {self.channel} was spawned by no tool call")
        call = ToolCall.get(call_id)
        if call is None:
            raise RuntimeError(f"tool call {call_id} spawning the artifact subagent on {self.channel} does not exist")
        params = call_params(call)
        name = params.get(Keys.name_)
        if not isinstance(name, str):
            raise RuntimeError(f"tool call {call_id} spawning the artifact subagent carries no '{Keys.name_}' param")
        artifact = ArtifactService.find(name)
        if artifact is None:
            raise RuntimeError(f"tool call {call_id} names artifact '{name}', which does not exist")
        return str(artifact.path)
