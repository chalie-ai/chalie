# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from dataclasses import dataclass
from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.list_threads import ListThreadsAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import MessageThreadParams
from exceptions import ThreadArchived
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript
from services.agent_service import AgentService

RECEIVED = (
    "Thread {thread} has received your message and will notify you if needs be. "
    "Do not expect a response unless you asked for it. "
    "You will be invoked again if the thread messages you"
)

_SELF = "Thread {thread_id} is this thread. Send to another thread_id from {list_threads}."
NOT_FOUND = "No thread with thread_id {thread_id}. Call {list_threads} for the ids."
_ARCHIVED = "Thread {thread} is archived. It takes no messages until the person restores it."


class MessageThreadAbility(Ability[MessageThreadParams]):
    NAME: ClassVar[str] = "message_thread"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = MessageThreadParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.thread_id, Keys.message)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "message thread",
        "tell another thread",
        "send to another session",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.thread_id: {"type": "integer", "description": f"The thread's thread_id, from {ListThreadsAbility.NAME}."},
            Keys.message: {"type": "string", "description": "What to send."},
        },
        "required": [Keys.thread_id, Keys.message],
    }

    def get_summary(self) -> str:
        return "Send a message to another of your chat threads; it opens a turn there."

    def get_examples(self) -> list[str]:
        return [
            "send the trip planning thread the hotel I settled on",
            "tell my other conversation the fence is booked",
            "message the thread working on the taxes the missing invoice number",
            "let the other session know the meeting moved to Thursday",
            "pass the config change to the chat debugging the deploy",
            "ask my other thread whether the tickets are already booked",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: MessageThreadParams) -> ToolResult:
        from configs.channels import UserConfig  # noqa: PLC0415
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        if mp.channel == Channel.USER and params.thread_id == mp.turn_id:
            return ToolResult.err(
                _SELF.format(thread_id=params.thread_id, list_threads=ListThreadsAbility.NAME),
                code="thread-self",
            )
        target = Thread.of(Channel.USER, params.thread_id)
        if target is None or target.user_id != mp.config.user_id:
            return ToolResult.err(
                NOT_FOUND.format(thread_id=params.thread_id, list_threads=ListThreadsAbility.NAME),
                code="thread-not-found",
            )
        if self.tool_call_id is None:
            raise RuntimeError(f"{self.NAME}: {mp.channel} turn {mp.turn_id} ran it without a tool_calls row")
        try:
            MessageProcessor.deliver(
                UserConfig(mp.config.user_id), params.message,
                role=sender_role(mp.channel, mp.turn_id), thread_id=params.thread_id,
                tool_call_id=self.tool_call_id,
            )
        except ThreadArchived:
            return ToolResult.err(_ARCHIVED.format(thread=thread_label(target)), code="thread-archived")
        return ToolResult.ok(RECEIVED.format(thread=thread_label(target)))


THREAD = "thread"
SCHEDULE = "schedule"
SUBAGENT = "subagent"
OUTSIDE_AGENT = "outside_agent"
GOAL_CRITIC = "goal_critic"

_WORDS = {
    THREAD: "thread",
    SCHEDULE: "schedule",
    SUBAGENT: "subagent",
    OUTSIDE_AGENT: "outside agent",
    GOAL_CRITIC: "critic",
}


@dataclass(frozen=True)
class Sender:
    """Who sent a message_thread message: the kind of channel it ran on and its name."""

    kind: str
    summary: str | None
    turn_id: int

    @property
    def label(self) -> str:
        return self.summary if self.summary is not None else f"#{self.turn_id}"

    @property
    def described(self) -> str:
        return f"{_WORDS.get(self.kind, self.kind)} {self.label}"


THREAD_MESSAGE = (
    "Thread {thread} (thread_id {thread_id}) has sent the following message; {message}\n---\n\n"
    f"If it asks for a reply, send it with `{MessageThreadAbility.NAME}` to thread_id {{thread_id}}."
)

SENDER_MESSAGE = "{sender} has sent the following message; {message}"


def thread_label(thread: Thread) -> str:
    return thread.summary if thread.summary is not None else f"#{thread.turn_id}"


def sender_role(channel: str, turn_id: int) -> str:
    return f"thread:{turn_id}" if channel == Channel.USER else f"{channel}:{turn_id}"


def sender(call: ToolCall) -> Sender:
    origin = Transcript.get(call.transcript_id)
    if origin is None or origin.turn_id is None:
        raise RuntimeError(f"{call.tool_name} call {call.id}: its row {call.transcript_id} is gone or has no turn")
    channel, turn_id = origin.channel, origin.turn_id
    agent = AgentService.of_channel(channel)
    if agent is not None:
        return Sender(SUBAGENT, f"{agent.type} #{agent.agent_id}", turn_id)
    external = f"{Channel.EXTERNAL_AGENT.value}:"
    if channel.startswith(external):
        return Sender(OUTSIDE_AGENT, channel.removeprefix(external), turn_id)
    thread = Thread.of(channel, turn_id)
    if thread is None:
        raise RuntimeError(f"{call.tool_name} call {call.id}: thread {turn_id} has no thread row")
    kind = THREAD if channel == Channel.USER else SCHEDULE if channel == Channel.SCHEDULE else channel
    return Sender(kind, thread.summary, turn_id)


def received(call: ToolCall, message: str) -> str:
    who = sender(call)
    if who.kind == THREAD:
        return THREAD_MESSAGE.format(thread=who.label, thread_id=who.turn_id, message=message)
    text = who.described
    return SENDER_MESSAGE.format(sender=text[:1].upper() + text[1:], message=message)


def speaker_label(who: Sender) -> str:
    if who.kind == THREAD:
        return f"Message from thread {who.label} (thread_id {who.turn_id})"
    return f"Message from {who.described}"
