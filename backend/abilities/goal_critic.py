# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.question import QuestionAbility
from configs.channels.goal_critic import GoalCriticConfig
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from contracts.params.goal_params_bag import GoalCriticParams
from contracts.params.param_bag import ParamBag
from models.goal import NOT_A_CHAT_THREAD, Goal, chat_thread
from models.transcript import Transcript
from models.turn_execution import TurnExecution

_PASSED = (
    "The goal labelled `{name}` with id `{goal_id}` passed critic review and is now done. "
    "Let the user know."
)

_FAILED = (
    "The goal labelled `{name}` with id `{goal_id}` did not pass critic review. "
    "The critic said: {reply}\n\n"
    "Fix what the critic found. Your next reply will be reviewed again. "
    f"If you need an answer from the user first, ask with the `{QuestionAbility.NAME}` tool."
)


class GoalCriticAbility(Ability[GoalCriticParams]):
    """Reviews one open goal of the thread in a new session; only the MessageProcessor dispatches it."""

    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "goal_critic"
    PARAMS: ClassVar[type[ParamBag] | None] = GoalCriticParams

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.goal_id: {"type": "integer", "description": "The goal's goal_id to review."},
        },
        "required": [Keys.goal_id],
    }

    def get_summary(self) -> str:
        return "Internal-only goal critic review. Never user-invocable."

    def get_examples(self) -> list[str]:
        return [
            "internal: review whether the work on goal 2 satisfies the user",
            "internal: check goal 1 with fresh eyes before answering",
        ]

    def get_search_tooltip(self) -> str:
        return "internal goal critic review"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: GoalCriticParams) -> ToolResult:
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        thread = chat_thread(mp.channel, mp.turn_id)
        if thread is None:
            return ToolResult.err(NOT_A_CHAT_THREAD, code="not-a-chat-thread")
        goal = Goal.in_thread(cast("int", thread.id), params.goal_id)
        if goal is None:
            return ToolResult.err(f"No goal {params.goal_id} in this thread.", code="goal-not-found")
        messages = "\n\n".join(
            row.content for row in Transcript.user_messages_since(mp.channel, mp.turn_id, goal.created_at or "")
        )
        last = mp.last_response
        child = MessageProcessor.process(
            GoalCriticConfig(goal, mp.config.user_id),
            raw_input=(
                f"Goal id: {goal.goal_id}\n"
                f"Goal: {goal.name}\n"
                f"Description: {goal.description}\n\n"
                f"The user's messages:\n{messages}\n\n"
                f"The agent's latest reply:\n{last.text if last is not None else ''}"
            ),
            metadata={
                "origin": mp.origin,
                "tool_call_id": self.tool_call_id,
                "provider_id": mp.provider_id,
                "thinking_level": mp.thinking_override or mp.thinking_level,
            },
        )
        reply = child.result()
        reviewed = Goal.in_thread(goal.thread_id, goal.goal_id)
        if reviewed is None or reviewed.status == PlanTaskStatus.CANCELLED.value:
            return ToolResult.err("The goal was cancelled.", code="goal-cancelled")
        if reviewed.status == PlanTaskStatus.DONE.value:
            return ToolResult.ok(_PASSED.format(name=goal.name, goal_id=goal.goal_id))
        execution = child.turn_execution_service.latest_for_turn()
        if child.crash_exception is not None or execution is None or execution.state != TurnExecution.COMPLETED:
            return ToolResult.err("The critic did not finish.", code="critic-unfinished")
        return ToolResult.ok(_FAILED.format(name=goal.name, goal_id=goal.goal_id, reply=reply))
