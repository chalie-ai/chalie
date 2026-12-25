# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import json
import logging
from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import FOLLOW_UP_BLOCK, Ability, B
from abilities._result import ToolResult
from configs.enums.config_type import ConfigTypeEnum
from exceptions import ThreadArchived
from models.agent import Agent
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from services.agent_service import CRASHED_TEXT, AgentService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from services.processor_config import ProcessorConfig

logger = logging.getLogger(__name__)

USER_STOPPED_TEXT = (
    "The user stopped this subagent before it finished. Do not retry it or "
    "delegate the same task again; answer with what you already have, or tell "
    "the user it was stopped."
)


def replies_late(kind: "ConfigTypeEnum | str | None") -> bool:
    return kind == ConfigTypeEnum.USER


def reply_label(name: str, n: int) -> str:
    return f"Reply from {name} #{n}"


class DelegateAbility(Ability[B], ABC):
    """Base class for the delegate tools that run their child turn through
    :meth:`spawn`."""

    FOLLOW_UP_TOOLS: ClassVar[tuple[str, ...]] = ()
    OPEN_TO_SUBAGENTS: ClassVar[bool] = False

    @classmethod
    @abstractmethod
    def child_config(cls, caller: "ProcessorConfig") -> "ProcessorConfig | None":
        pass

    def spawn(self, config: "ProcessorConfig", instructions: str) -> "MessageProcessor":
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")

        child = MessageProcessor.process(
            config,
            raw_input=instructions,
            metadata={
                "origin": mp.origin,
                "tool_call_id": self.tool_call_id,
                "agent": Agent(
                    type=self.NAME, prompt=instructions,
                    spawned_by_channel=mp.channel, spawned_in_turn=mp.turn_id,
                    context_id=mp.uid,
                ),
                "provider_id": mp.provider_id,
                "thinking_level": mp.thinking_override or mp.thinking_level,
            },
        )
        mp.tool_call_service.reemit(self.tool_call_id)
        return child

    def delegate(self, instructions: str, *, hint: str) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        config = self.child_config(mp.config)
        if config is None:
            raise RuntimeError(f"{self.NAME}.run() reached delegate() for a caller that may not start one")
        child = self.spawn(config, instructions)
        if replies_late(mp.config.type()):
            return self.started(child)
        result = self.wait_for(child, hint=hint)
        call = ToolCall.get(self.tool_call_id) if self.tool_call_id is not None else None
        if result.status == "success" and call is not None:
            follow_on = self.answer_follow_on(call_params(call))
            if follow_on is not None:
                mp.queue_follow_on(*follow_on)
        return result

    def wait_for(self, child: "MessageProcessor", *, hint: str) -> ToolResult:
        answer = child.result()
        if child.execution is not None and child.execution.state == TurnExecution.CANCELLED:
            return ToolResult.err(USER_STOPPED_TEXT, code="delegate-stopped")
        return delegate_result(answer, hint=hint)

    def started(self, child: "MessageProcessor") -> ToolResult:
        if child.agent is None:
            raise RuntimeError(f"{self.NAME}'s child turn {child.turn_id} opened without its agent row")
        n = child.agent.agent_id
        return ToolResult.ok(
            f"Subagent {self.NAME} #{n} has been spawned. It will reply to you once it's done as "
            f"\"{reply_label(self.NAME, n)}\". Acknowledge to the user that the agent has been "
            "spawned and you'll be invoked automatically once it replies."
        )

    def answer_follow_on(self, params: dict[str, object]) -> tuple[str, dict[str, object]] | None:
        """Invoked by delegate() and reply_follow_on to name a follow-on tool call."""
        return None

    def follow_up(self, tr: ToolResult, action: "str | None") -> str:
        """Invoked by DispatchService._execute on tool dispatch."""
        if self.mp is not None and replies_late(self.mp.config.type()):
            return ""
        return super().follow_up(tr, action)


def delegate_result(result: str, *, hint: str) -> ToolResult:
    if not result.strip():
        return ToolResult.err(
            "The delegate finished without producing an answer "
            "(it exhausted its iteration budget or was cancelled).",
            code="delegate-no-answer",
            hint=hint,
        )
    return ToolResult.ok(result)


def replying_tools(tool_name: str) -> tuple[str, ...]:
    from abilities._registry import AbilityRegistry  # noqa: PLC0415

    from abilities.create_thread import THREAD_TOOLS  # noqa: PLC0415
    from abilities.message_parent import MessageParentAbility  # noqa: PLC0415
    from abilities.message_subagent import MessageSubagentAbility  # noqa: PLC0415
    from abilities.message_thread import MessageThreadAbility  # noqa: PLC0415

    if tool_name == MessageParentAbility.NAME:
        return (MessageSubagentAbility.NAME,)
    if tool_name in THREAD_TOOLS:
        return (MessageThreadAbility.NAME,)
    if not AbilityRegistry.is_watchable_delegate(tool_name):
        return ()
    ability = cast("DelegateAbility", AbilityRegistry.get(tool_name))
    return (ability.NAME, *ability.FOLLOW_UP_TOOLS)


def agent_config(agent: Agent, user_id: int) -> "ProcessorConfig":
    from abilities._registry import AbilityRegistry  # noqa: PLC0415
    from configs.channels import UserConfig  # noqa: PLC0415

    delegate = AbilityRegistry.get(agent.type)
    if not isinstance(delegate, DelegateAbility):
        raise RuntimeError(f"subagent #{agent.agent_id}: {agent.type} is not a delegate")
    config = delegate.child_config(UserConfig(user_id))
    if config is None:
        raise RuntimeError(f"subagent #{agent.agent_id}: {agent.type} runs no turn for the chat")
    return config.on_channel(agent.channel)


def reply_to_caller(channel: str, turn_id: int, answer: str) -> None:
    from abilities.message_parent import ended_on_message_parent, holds  # noqa: PLC0415
    from configs.channels import UserConfig  # noqa: PLC0415
    from controllers.message_processor import MessageProcessor  # noqa: PLC0415
    from services.turn_execution_service import STOP_REASON_PARENT_STOPPED  # noqa: PLC0415

    agent = AgentService.of_channel(channel)
    if agent is None or not holds(agent):
        return
    rows = Transcript.by_turn(channel, turn_id)
    if rows and rows[0]["role"] == "memory":
        return
    starts, _ = Transcript.turn_starts(channel, turn_id, 1, None)
    opener = starts[0] if starts else None

    name = agent.type
    execution = TurnExecution.latest(channel, turn_id)
    if execution is None or execution.ended_at is None:
        raise RuntimeError(f"{name} #{agent.agent_id} turn {turn_id} ended without a closed turn execution")
    response_id: int | None = None
    if execution.state == TurnExecution.COMPLETED:
        if ended_on_message_parent(channel, turn_id, opener):
            logger.info("[DELEGATE] %s #%d turn %d: ended on a message to its caller, no reply",
                        name, agent.agent_id, turn_id)
            return
        if answer.strip():
            text = answer
            response_id = Transcript.last_answer_id(channel, turn_id)
            if response_id is None:
                raise RuntimeError(f"{name} #{agent.agent_id} turn {turn_id} answered without a settled row")
        else:
            text = f"This {name} finished without an answer."
    elif execution.state == TurnExecution.CANCELLED:
        if execution.stop_reason == STOP_REASON_PARENT_STOPPED:
            logger.info("[DELEGATE] %s #%d turn %d: stopped by its caller, no reply", name, agent.agent_id, turn_id)
            return
        text = USER_STOPPED_TEXT
    elif execution.state == TurnExecution.CRASHED:
        text = CRASHED_TEXT
    else:
        raise RuntimeError(f"{name} #{agent.agent_id} turn {turn_id} ended in unexpected state {execution.state!r}")

    call_id = AgentService.spawn_call_id(agent)
    if call_id is None:
        raise RuntimeError(f"{name} #{agent.agent_id}: the call that spawned it no longer exists")
    parent = Thread.of(agent.spawned_by_channel, agent.spawned_in_turn)
    if parent is None:
        raise RuntimeError(f"{name} #{agent.agent_id}: parent thread {agent.spawned_in_turn} has no thread row")
    try:
        opened = MessageProcessor.deliver(
            UserConfig(parent.user_id), text, role=agent.channel, thread_id=agent.spawned_in_turn,
            tool_call_id=call_id, response_id=response_id,
        )
    except ThreadArchived:
        logger.info("[DELEGATE] %s #%d turn %d: thread %d is archived, reply dropped",
                    name, agent.agent_id, turn_id, agent.spawned_in_turn)
        return
    logger.info(
        "[DELEGATE] %s #%d turn %d: reply sent to %s (%s)", name, agent.agent_id, turn_id,
        agent.spawned_by_channel, f"turn {opened.turn_id}" if opened is not None else "queued",
    )


def delegate_call(row: Transcript) -> ToolCall | None:
    from abilities._registry import AbilityRegistry  # noqa: PLC0415

    link = row.tool_call_id
    call = ToolCall.get(int(link)) if link is not None and link.isdecimal() else None
    if call is None or not AbilityRegistry.is_watchable_delegate(call.tool_name):
        return None
    return call


def reply_follow_up(row: Transcript, response_id: int | None) -> str:
    from abilities._registry import AbilityRegistry  # noqa: PLC0415

    if response_id is None:
        return ""
    call = delegate_call(row)
    if call is None:
        raise RuntimeError(f"transcript row {row.id} carries answer row {response_id} but no delegate call")
    answer = Transcript.get(response_id)
    if answer is None:
        raise RuntimeError(f"transcript row {row.id} carries answer row {response_id}, which does not exist")
    follow_up = AbilityRegistry.get(call.tool_name).follow_up(ToolResult.ok(answer.content), None)
    return f"\n{FOLLOW_UP_BLOCK.format(text=follow_up)}" if follow_up else ""


def reply_follow_on(row: Transcript, response_id: int | None) -> tuple[str, dict[str, object]] | None:
    """Invoked by MessageProcessor._setup to open a delegate reply's turn."""
    from abilities._registry import AbilityRegistry  # noqa: PLC0415

    if response_id is None:
        return None
    call = delegate_call(row)
    if call is None:
        return None
    delegate = cast("DelegateAbility", AbilityRegistry.get(call.tool_name))
    return delegate.answer_follow_on(call_params(call))


def call_params(call: ToolCall) -> dict[str, object]:
    return cast("dict[str, object]", json.loads(call.params))
