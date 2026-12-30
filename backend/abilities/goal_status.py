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
from abilities.goals import GoalsAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from contracts.params.goal_params_bag import GoalStatusParams
from contracts.params.param_bag import ParamBag
from models.goal import NOT_A_CHAT_THREAD, Goal, chat_thread
from services.database import Database


class GoalStatusAbility(Ability[GoalStatusParams]):
    """Move one of the thread's goals to a new status."""

    NAME: ClassVar[str] = "goal_status"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.PRODUCTIVITY
    PARAMS: ClassVar[type[ParamBag] | None] = GoalStatusParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.goal_id, Keys.status)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "update a goal's status",
        "mark a goal done",
        "start a goal",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.goal_id: {"type": "integer", "description": f"The goal's goal_id, from {GoalsAbility.NAME}."},
            Keys.status: {
                "type": "string",
                "enum": [status.value for status in PlanTaskStatus],
                "description": "The goal's new status.",
            },
        },
        "required": [Keys.goal_id, Keys.status],
    }

    def get_summary(self) -> str:
        return "Update the status of one of the thread's goals."

    def get_examples(self) -> list[str]:
        return [
            "mark goal 2 as in progress",
            "goal 1 is done",
            "set goal 3 to cancelled",
            "move the house goal back to todo",
            "start goal 4",
            "close out goal 2, it is finished",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: GoalStatusParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        review = mp.config.goal_under_review
        if review is not None:
            goal = Goal.in_thread(review.thread_id, params.goal_id) if params.goal_id == review.goal_id else None
        else:
            thread = chat_thread(mp.channel, mp.turn_id)
            if thread is None:
                return ToolResult.err(NOT_A_CHAT_THREAD, code="not-a-chat-thread")
            goal = Goal.in_thread(cast("int", thread.id), params.goal_id)
        if goal is None:
            return ToolResult.err(f"No goal {params.goal_id} in this thread.", code="goal-not-found")
        with Database.transaction():
            goal.set_status(params.status)
        return ToolResult.ok({"goal_id": goal.goal_id, "name": goal.name, "status": goal.status})