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
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.goal_params_bag import SetGoalParams
from contracts.params.param_bag import ParamBag
from models.goal import NOT_A_CHAT_THREAD, Goal, chat_thread
from services.database import Database


class SetGoalAbility(Ability[SetGoalParams]):
    """Set a goal the user wants met in the current thread."""

    NAME: ClassVar[str] = "set_goal"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.PRODUCTIVITY
    PARAMS: ClassVar[type[ParamBag] | None] = SetGoalParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.name_, Keys.description)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "set a goal",
        "track the user's goal",
        "target to meet",
    )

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
            "Set a goal the user wants met. Always use this when the request takes several steps or "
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
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        thread = chat_thread(mp.channel, mp.turn_id)
        if thread is None:
            return ToolResult.err(NOT_A_CHAT_THREAD, code="not-a-chat-thread")
        thread_id = cast("int", thread.id)
        goal = Goal(thread_id=thread_id, name=params.name, description=params.description)
        with Database.transaction():
            goal.insert()
        return ToolResult.ok({"goal_id": goal.goal_id, "name": goal.name, "status": goal.status})