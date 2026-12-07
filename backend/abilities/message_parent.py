

from __future__ import annotations

import json
import logging
from typing import ClassVar

from abilities._ability import Ability
from abilities._agents import label
from abilities._result import ToolResult
from abilities.message_subagent import MessageSubagentAbility
from abilities.message_thread import THREAD_MESSAGE, MessageThreadAbility, sender as thread_sender, thread_label
from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from contracts.params.agent_params_bag import MessageParentParams
from contracts.params.param_bag import ParamBag
from exceptions import ThreadArchived
from models.agent import Agent
from models.tool_call import ToolCall
from models.transcript import Transcript
from services.agent_service import AgentService
from services.turn_compaction_service import COMPACTIONS

logger = logging.getLogger(__name__)

_SENT = "Message sent."
_FOLLOW_UP = (
    "You'll be invoked again once the reply lands. "
    "If there is nothing else you can do without the answer just stop."
)


class MessageParentAbility(Ability[MessageParentParams]):
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "message_parent"
    PARAMS: ClassVar[type[ParamBag] | None] = MessageParentParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.message,)}

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.message: {"type": "string", "description": "What to send."},
        },
        "required": [Keys.message],
    }

    def get_summary(self) -> str:
        return "Send a message to the agent that spawned you. You are invoked again when its reply lands."

    def get_examples(self) -> list[str]:
        return [
            "ask which account to use",
            "ask for the missing file path",
            "report progress on the task",
            "ask whether to include last year's results",
            "check which of two readings of the task is meant",
            "say the search has found nothing so far",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def get_follow_up(self, tr: ToolResult) -> str:
        return _FOLLOW_UP

    def run(self, params: MessageParentParams) -> ToolResult:
        from configs.channels import UserConfig  # noqa: PLC0415
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        if mp.agent is None:
            raise RuntimeError(f"{self.NAME}: {mp.channel} turn {mp.turn_id} ran it on a turn that is not a subagent's")
        if self.tool_call_id is None:
            raise RuntimeError(f"{self.NAME}: {mp.channel} turn {mp.turn_id} ran it without a tool_calls row")
        try:
            MessageProcessor.deliver(
                UserConfig(), params.message, role=mp.channel, thread_id=mp.agent.spawned_in_turn,
                tool_call_id=self.tool_call_id,
            )
        except ThreadArchived:
            logger.info("[MESSAGE_PARENT] %s turn %d: thread %d is archived, message dropped",
                        mp.channel, mp.turn_id, mp.agent.spawned_in_turn)
        return ToolResult.ok(_SENT)


WAITING_REMINDER = (
    "When this turn began, these subagents were waiting for your reply: {agents}. "
    f"Reply with `{MessageSubagentAbility.NAME}` so they can continue."
)

SPAWN_TASK = "## Task\n{task}\n\n{context}## Instructions\n{instructions}"

SPAWN_CONTEXT = (
    "## Context\n"
    "Below is a snippet of what the parent agent is working on so you can better orient yourself on this task;\n"
    "{context}\n\n"
)

SPAWN_INSTRUCTIONS_ASK = (
    "You have been spawned by another agent to perform the `task` above. "
    "Perform this ask to the best of your ability. "
    f"If you need to ask questions or provide status updates use the `{MessageParentAbility.NAME}`. "
    "Only provide updates and ask questions if you take decisions or change anything from the provided plan "
    "of action. If the task is clear and you can complete it exactly as described simply finish it and your "
    "response will automatically reach the agent that spawned you."
)

SPAWN_INSTRUCTIONS_FINISH = (
    "You have been spawned by another agent to perform the `task` above. "
    "Perform this ask to the best of your ability. "
    "Simply finish it and your response will automatically reach the agent that spawned you."
)

PARENT_RESPONSE = (
    "## What you sent to the parent agent\n{sent}\n\n"
    "## Parent response\n{response}\n\n"
    "## Instructions\n"
    "Use the response to continue your work if anything else is left pending. "
    "Do not acknowledge the receipt of this message, simply carry on whatever is left if any. "
    "Your final response will be delivered automatically to the parent agent."
)

SUBAGENT_MESSAGE = (
    "Agent {agent_id} has sent the following message; {message}.\n---\n\n"
    f"Reply to the agent by using the {MessageSubagentAbility.NAME} to acknowledge the receipt of this message. "
    "If they have questions or you need to provide additional context, do so. "
    "If everything is clear and no follow up is needed simply acknowledge receipt."
)


def holds(agent: Agent | None) -> bool:
    return agent is not None and agent.spawned_by_channel == Channel.USER


def first_turn(agent: Agent, task: str) -> str:
    context = ""
    if agent.context_id is not None:
        row = Transcript.get(agent.context_id)
        if row is None:
            raise RuntimeError(f"subagent #{agent.agent_id}: its context row {agent.context_id} is gone")
        context = SPAWN_CONTEXT.format(context=row.content)
    instructions = SPAWN_INSTRUCTIONS_ASK if holds(agent) else SPAWN_INSTRUCTIONS_FINISH
    return SPAWN_TASK.format(task=task, context=context, instructions=instructions)


def later_turn(channel: str, previous_turn: int, message: str) -> str:
    sent = [
        call
        for call in ToolCall.by_turn(channel, previous_turn)
        if call.tool_name == MessageParentAbility.NAME and call.state == ToolCall.DONE
    ]
    if not sent:
        return message
    return PARENT_RESPONSE.format(sent=json.loads(sent[-1].params)[Keys.message], response=message)


def chat_turn(opener: int | None, message: str) -> str:
    call = None if opener is None else ToolCall.get(opener)
    if call is None:
        return message
    if call.tool_name == MessageParentAbility.NAME:
        return SUBAGENT_MESSAGE.format(agent_id=sender(call).agent_id, message=message)
    if call.tool_name == MessageThreadAbility.NAME:
        thread = thread_sender(call)
        return THREAD_MESSAGE.format(thread=thread_label(thread), thread_id=thread.turn_id, message=message)
    return message


def _origin(call: ToolCall) -> Transcript:
    origin = Transcript.get(call.transcript_id)
    if origin is None or origin.turn_id is None:
        raise RuntimeError(f"{call.tool_name} call {call.id}: its row {call.transcript_id} is gone or has no turn")
    return origin


def sender(call: ToolCall) -> Agent:
    origin = _origin(call)
    agent = AgentService.of_channel(origin.channel)
    if agent is None:
        raise RuntimeError(f"{call.tool_name} call {call.id}: {origin.channel} has no subagent")
    return agent


def _last_model_call(channel: str, turn_id: int) -> "ToolCall | None":
    calls = [call for call in ToolCall.by_turn(channel, turn_id) if call.tool_name not in COMPACTIONS]
    return calls[-1] if calls else None


def ended_on_message_parent(channel: str, turn_id: int) -> bool:
    call = _last_model_call(channel, turn_id)
    return call is not None and call.tool_name == MessageParentAbility.NAME and call.state == ToolCall.DONE


def waiting_reminder(channel: str, thread_id: int, opener: int | None) -> str:
    agents = [
        agent
        for agent in (
            Agent.filter("status", Agent.WAITING)
            .filter("spawned_by_channel", channel)
            .filter("spawned_in_turn", thread_id)
            .order_by("agent_id ASC")
            .get()
        )
        if not AgentService.archived(agent)
        and (call := _last_model_call(agent.channel, agent.turn_id)) is not None
        and call.id != opener
        and Transcript.filter("channel", channel).filter("tool_call_id", str(call.id)).exists()
    ]
    if not agents:
        return ""
    return WAITING_REMINDER.format(agents=", ".join(label(agent) for agent in agents))
