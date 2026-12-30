# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar

from abilities._agents import AgentAbility
from abilities._result import ToolResult
from contracts.params.agent_params_bag import ListAgentsParams
from contracts.params.param_bag import ParamBag
from models.agent import Agent
from services.agent_service import LIST_WITHIN, AgentService

_FIELDS = ("agent_id", "type", "summary", "status")
_NO_AGENTS = "You have no subagents"


class ListAgentsAbility(AgentAbility[ListAgentsParams]):
    NAME: ClassVar[str] = "list_agents"
    PARAMS: ClassVar[type[ParamBag] | None] = ListAgentsParams
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("list subagents", "running agents", "my agents")

    _PARAMETERS: ClassVar[dict[str, object]] = {"type": "object", "properties": {}}

    def get_summary(self) -> str:
        return "List the subagents you spawned."

    def get_examples(self) -> list[str]:
        return [
            "which subagents are still running?",
            "list the agents I started",
            "are any of my background agents still working?",
            "show me the subagents in progress",
            "what agents have I spawned that haven't finished?",
            "find the agent_id of the running browser task",
        ]

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ListAgentsParams) -> ToolResult:
        listed = [
            AgentService.view(agent)
            for agent in Agent.spawned_on(self.bound().channel, self.bound().turn_id)
            if self.mine(agent) and not AgentService.archived(agent, LIST_WITHIN)
        ]
        if not listed:
            return ToolResult.ok(_NO_AGENTS)
        return ToolResult.ok([{key: view[key] for key in _FIELDS} for view in listed])
