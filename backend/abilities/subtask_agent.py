# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, cast

from abilities._agents import label
from abilities._delegate import DelegateAbility, replies_late, reply_label
from abilities._result import ToolResult
from abilities.message_parent import MessageParentAbility, sender
from abilities.message_thread import MessageThreadAbility, thread_label
from abilities.message_thread import sender as thread_sender
from configs.channels import (
    EAMPConfig,
    ExternalAgentSubtaskAgentConfig,
    ScheduledSubtaskAgentConfig,
    UserSubtaskAgentConfig,
)
from configs.enums.ability_category import AbilityCategory
from configs.enums.channels import Channel, delegate_type
from configs.enums.config_type import ConfigTypeEnum
from configs.enums.param_key import Keys
from contracts.params.delegate_params_bag import DelegateParamsBag
from contracts.params.param_bag import ParamBag
from models.tool_call import ToolCall
from models.transcript import Transcript
from services.agent_service import AgentService

if TYPE_CHECKING:
    from services.processor_config import ProcessorConfig

_DO_IT_YOURSELF = "Do the work yourself in this turn."


class SubtaskAgentAbility(DelegateAbility[DelegateParamsBag]):
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"start": (Keys.instructions,)}
    NAME: ClassVar[str] = "subtask_agent"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    PARAMS: ClassVar[type[ParamBag] | None] = DelegateParamsBag

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "subtask", "background task", "parallel work", "long task", "clean context",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {"type": "string", "enum": ["start"]},
            Keys.instructions: {
                "type": "string",
                "description": (
                    "start: the whole task, written to stand alone — the subtask sees "
                    "only the message that started this turn, so include every input, "
                    "file path, constraint and expected output it needs."
                ),
            },
        },
        "required": [Keys.action],
    }

    def get_summary(self) -> str:
        if self.mp is not None and not replies_late(self.mp.config.type()):
            return (
                "Start a subtask: a turn with your own tools, settings and "
                "permissions but a clean context — it sees only the message "
                "that started this turn, so give it the whole task. The call "
                "waits for it and returns its answer. Use it for longer work "
                "to keep your context clean."
            )
        return (
            "Start a subtask: a background turn with your own tools, settings "
            "and permissions but a clean context — it sees only the message "
            "that started this turn, so give it the whole task. It returns at "
            "once with the subtask's number and you keep working; its answer arrives "
            'later as a new message labelled "Reply from subtask_agent #N". Use it '
            "for longer work to keep your context clean."
        )

    def get_examples(self) -> list[str]:
        return [
            "run a subtask to migrate this database schema in the background",
            "start a subtask that refactors the auth module and verifies the tests still pass",
            "kick off a parallel subtask to summarize these ten reports",
            "use a subtask for this long batch re-index so we can keep talking",
            "hand the full data-cleaning job to a subtask with a clean context",
            "start a subtask to draft the release notes from the commit log",
            "run a background subtask that validates every config file and lists the failures",
            "offload this research to a subtask so my context stays clean",
        ]

    def get_search_tooltip(self) -> str:
        return "Use this for longer work to keep your context clean"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: DelegateParamsBag) -> ToolResult:
        return self.delegate(params.instructions, hint=_DO_IT_YOURSELF)

    @classmethod
    def child_config(cls, caller: "ProcessorConfig") -> "ProcessorConfig":
        kind = caller.type()
        if kind == ConfigTypeEnum.USER:
            return UserSubtaskAgentConfig()
        if kind == ConfigTypeEnum.SCHEDULED:
            return ScheduledSubtaskAgentConfig()
        eamp = cast("EAMPConfig", caller)
        return ExternalAgentSubtaskAgentConfig(eamp._agent_name, eamp._project)


def speaker(row: Transcript, *, interface: bool = False) -> str | None:
    link = row.tool_call_id
    if link is None or not link.isdecimal():
        return None
    if delegate_type(row.channel) is not None:
        first = Transcript.filter("channel", row.channel).order_by("id ASC").first()
        if first is not None and first.id == row.id:
            return "Task from Chalie" if delegate_type(row.channel) == SubtaskAgentAbility.NAME else None
        return "Message from Chalie" if interface else None
    if row.channel in (Channel.USER, Channel.SCHEDULE):
        call = ToolCall.get(int(link))
        if call is None:
            return "Reply from a delegate"
        if call.tool_name == MessageParentAbility.NAME:
            return f"Message from {label(sender(call))}"
        if call.tool_name == MessageThreadAbility.NAME:
            thread = thread_sender(call)
            return f"Message from thread {thread_label(thread)} (thread_id {thread.turn_id})"
        call_id = cast("int", call.id)
        entry = Transcript.delegate_turns(
            {call_id: (call.created_at, call.ended_at)},
        ).get(call_id)
        agent = AgentService.of_channel(cast("str", entry["channel"])) if entry is not None else None
        if agent is None:
            return f"Reply from {call.tool_name}"
        return reply_label(agent.type, agent.agent_id)
    return None


def reply_from(tool_call_id: str | None, channel: str) -> dict[str, str | None] | None:
    link = tool_call_id
    if link is None or not link.isdecimal() or channel not in (Channel.USER, Channel.SCHEDULE):
        return None
    call = ToolCall.get(int(link))
    if call is None:
        return {"tool_name": None, "summary": None, "kind": "reply"}
    if call.tool_name == MessageParentAbility.NAME:
        agent = sender(call)
        return {"tool_name": agent.type, "summary": AgentService.summary(agent), "kind": "message"}
    if call.tool_name == MessageThreadAbility.NAME:
        thread = thread_sender(call)
        return {"tool_name": MessageThreadAbility.NAME, "summary": thread.summary or "", "kind": "thread"}
    return {"tool_name": call.tool_name, "summary": call.summary or "", "kind": "reply"}
