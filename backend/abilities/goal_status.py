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
from abilities.goals import GoalsAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from contracts.params.goal_params_bag import GoalStatusParams
from contracts.params.param_bag import ParamBag
from contracts.params.plan_params_bag import require_status


class GoalStatusAbility(GoalAbility[GoalStatusParams]):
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

    def _statuses(self) -> tuple[str, ...]:
        if self.mp is not None and Keys.goal_id in self.mp.metadata:
            return (PlanTaskStatus.DONE.value,)
        return PlanTaskStatus.values()

    def get_parameters(self) -> dict[str, object]:
        return {
            "type": "object",
            "properties": {
                Keys.goal_id: {"type": "integer", "description": f"The goal's goal_id, from {GoalsAbility.NAME}."},
                Keys.status: {
                    "type": "string",
                    "enum": list(self._statuses()),
                    "description": "The goal's new status.",
                },
            },
            "required": [Keys.goal_id, Keys.status],
        }

    def run(self, params: GoalStatusParams) -> ToolResult:
        if isinstance(status := require_status(params.status, self._statuses()), ToolResult):
            return status
        if isinstance(goal := self.goal(params.goal_id), ToolResult):
            return goal
        goal.set_status(status, reviewed=self.reviewing(params.goal_id))
        return ToolResult.ok({"goal_id": goal.id, "name": goal.name, "status": status.value})
