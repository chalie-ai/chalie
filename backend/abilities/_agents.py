# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from abc import ABC
from typing import TYPE_CHECKING, ClassVar

from abilities._ability import Ability, B
from abilities._delegate import replies_late
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from models.agent import Agent
from services.agent_service import AgentService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

ARCHIVED_TEXT = "Subagent {type} #{agent_id} has been archived. Spawn a new one for this work."


class AgentAbility(Ability[B], ABC):
    """Abstract (lists ``ABC`` directly), so it is never registered as a tool
    in its own right; each concrete tool fills in the getters and ``run()``."""

    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def bound(self) -> MessageProcessor:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        return mp

    def mine(self, agent: Agent) -> bool:
        from abilities._registry import AbilityRegistry  # noqa: PLC0415

        mp = self.bound()
        return (
            AbilityRegistry.is_watchable_delegate(agent.type)
            and replies_late(mp.config.type())
            and agent.spawned_by_channel == mp.channel
            and agent.spawned_in_turn == mp.turn_id
        )

    def owned(self, agent_id: int) -> Agent | ToolResult:
        agent = Agent.by_id(agent_id)
        if agent is None or not self.mine(agent):
            return not_found(agent_id)
        if AgentService.archived(agent):
            return ToolResult.err(ARCHIVED_TEXT.format(type=agent.type, agent_id=agent.agent_id), code="agent-archived")
        return agent


def not_found(agent_id: int) -> ToolResult:
    return ToolResult.err(f"No subagent with agent_id {agent_id}.", code="agent-not-found")


def label(agent: Agent) -> str:
    return f"{agent.type} #{agent.agent_id}"

