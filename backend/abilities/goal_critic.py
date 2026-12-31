# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar

from abilities._goals import GoalAbility
from abilities._result import ToolResult
from abilities.question import QuestionAbility
from configs.channels.goal_critic import GoalCriticConfig
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from contracts.params.goal_params_bag import GoalCriticParams
from contracts.params.param_bag import ParamBag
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


class GoalCriticAbility(GoalAbility[GoalCriticParams]):
    """Reviews one goal of the thread in a new session; only the MessageProcessor dispatches it."""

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
        if isinstance(goal := self.goal(params.goal_id), ToolResult):
            return goal
        goal.set_status(PlanTaskStatus.IN_PROGRESS)
        mp = self.bound()
        messages = "\n\n".join(
            row.content for row in Transcript.user_messages_since(mp.channel, mp.turn_id, goal.transcript_id)
        )
        child = self.open_child(
            GoalCriticConfig(mp.config.user_id),
            raw_input=(
                f"Goal id: {goal.id}\n"
                f"Goal: {goal.name}\n"
                f"Description: {goal.description}\n\n"
                f"The user's messages:\n{messages}\n\n"
                f"The agent's latest reply:\n{mp.answer_text}"
            ),
            goal_id=goal.id,
        )
        reply = child.result()
        if isinstance(goal := self.goal(params.goal_id), ToolResult):
            return goal
        if goal.status == PlanTaskStatus.CANCELLED.value:
            return ToolResult.err("The goal was cancelled.", code="goal-cancelled")
        if goal.status == PlanTaskStatus.DONE.value:
            goal.mark_reviewed()
            return ToolResult.ok(_PASSED.format(name=goal.name, goal_id=goal.id))
        if child.execution is None or child.execution.state != TurnExecution.COMPLETED:
            return ToolResult.err("The critic did not finish.", code="critic-unfinished")
        return ToolResult.ok(_FAILED.format(name=goal.name, goal_id=goal.id, reply=reply))
