# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import json
from typing import ClassVar, cast

from abilities._agents import ARCHIVED_TEXT, AgentAbility, label
from abilities._delegate import agent_config, reply_label
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.agent_params_bag import AgentMessageParams
from contracts.params.param_bag import ParamBag
from exceptions import ThreadArchived
from models.agent import Agent
from models.tool_call import ToolCall
from services.agent_service import AgentService

_SENT = 'Message sent to subagent {label}. Its reply will reach you as "{reply}".'


class MessageSubagentAbility(AgentAbility[AgentMessageParams]):
    NAME: ClassVar[str] = "message_subagent"
    PARAMS: ClassVar[type[ParamBag] | None] = AgentMessageParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.agent_id, Keys.message)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("message agent", "tell subagent", "reply to subagent")

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.agent_id: {
                "type": "integer",
                "description": "The agent_id of a subagent you spawned, running or finished.",
            },
            Keys.message: {"type": "string", "description": "What to tell the subagent."},
        },
        "required": [Keys.agent_id, Keys.message],
    }

    def get_summary(self) -> str:
        return (
            "Send a message to a subagent you spawned, or reply to one it sent you. "
            "A finished subagent picks up again with all its earlier work."
        )

    def get_examples(self) -> list[str]:
        return [
            "tell the subagent to focus on prices only",
            "send agent 2 the file path it asked for",
            "reply to the subagent's question",
            "let the web search know I only want results from this year",
            "tell the code agent to skip the tests",
            "answer the browsing agent: use the second account",
        ]

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: AgentMessageParams) -> ToolResult:
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        agent = self.owned(params.agent_id)
        if isinstance(agent, ToolResult):
            return agent
        try:
            MessageProcessor.deliver(
                agent_config(agent, self.bound().config.user_id), params.message,
                role=self.bound().channel, thread_id=agent.turn_id,
                tool_call_id=self.tool_call_id, origin=self.bound().origin,
            )
        except ThreadArchived:
            return ToolResult.err(
                ARCHIVED_TEXT.format(type=agent.type, agent_id=agent.agent_id), code="agent-archived",
            )
        return ToolResult.ok(_SENT.format(label=label(agent), reply=reply_label(agent.type, agent.agent_id)))


def running_subagents(channel: str, turn_id: int) -> list[Agent]:
    messaged = [
        cast("AgentMessageParams", AgentMessageParams.from_params(json.loads(call.params))).agent_id
        for call in ToolCall.by_turn(channel, turn_id)
        if call.tool_name == MessageSubagentAbility.NAME and call.state == ToolCall.DONE
    ]
    return [
        agent for agent in Agent.in_progress(channel, turn_id, messaged) if not AgentService.archived(agent)
    ]


def awaits_reply(channel: str, turn_id: int) -> bool:
    return bool(running_subagents(channel, turn_id))
