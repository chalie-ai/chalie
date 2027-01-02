# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar, cast

from abilities._goals import GoalAbility
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from contracts.params.goal_params_bag import SetGoalParams
from contracts.params.param_bag import ParamBag
from models.goal import Goal


class SetGoalAbility(GoalAbility[SetGoalParams]):
    """Set a goal the user wants met in the current thread."""

    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "set_goal"
    PARAMS: ClassVar[type[ParamBag] | None] = SetGoalParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.name_, Keys.description)}

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.name_: {"type": "string", "description": "Brief name of the goal, 1-5 words"},
            Keys.description: {"type": "string", "description": "What the user wants achieved, in detail"},
        },
        "required": [Keys.name_, Keys.description],
    }

    def get_summary(self) -> str:
        return (
            "Set a goal the user wants met. Always call this first, before any other tool, when the request takes several steps or "
            "should end in a finished piece of work, such as building, researching or fixing something. "
            "Don't use it for quick questions or single-step tasks."
        )

    def get_examples(self) -> list[str]:
        return [
            "make the avatar ultra-realistic, keep going until it looks like a photo",
            "keep fixing the tests until they all pass",
            "get the page load under one second",
            "don't stop until the logo matches the brand colours",
            "rewrite the essay until it reads at a B2 level",
            "tune the model until accuracy is above 90%",
        ]

    def get_search_tooltip(self) -> str:
        return "Set a goal the user wants met."

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: SetGoalParams) -> ToolResult:
        mp = self.bound()
        if isinstance(thread := self.thread(), ToolResult):
            return thread
        if mp.uid is None or mp.current_transcript_id is None:
            return ToolResult.err("A goal needs a current chat request.", code="no-request")
        with mp.db.transaction():
            existing = (
                Goal.filter("thread_id", thread.id)
                .filter("transcript_id", mp.uid, ">=")
                .filter("name", params.name)
                .first()
            )
            if existing is not None:
                return ToolResult.err(
                    f"Goal {existing.id} already exists for this request ({existing.status}).",
                    code="duplicate-goal",
                )
            goal = Goal(
                thread_id=cast("int", thread.id),
                transcript_id=mp.current_transcript_id,
                name=params.name,
                description=params.description,
                status=PlanTaskStatus.TODO.value,
            ).save()
        return ToolResult.ok({"goal_id": goal.id, "name": goal.name, "status": goal.status})
