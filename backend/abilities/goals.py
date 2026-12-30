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
from contracts.params.goal_params_bag import GoalsParams
from contracts.params.param_bag import ParamBag
from models.goal import NOT_A_CHAT_THREAD, Goal, chat_thread
from services.locale_service import LOCAL_ISO_FMT, format_date

_NO_GOALS = "This thread has no goals yet."


class GoalsAbility(Ability[GoalsParams]):
    """List the thread's goals or read one goal in full."""

    NAME: ClassVar[str] = "goals"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.PRODUCTIVITY
    PARAMS: ClassVar[type[ParamBag] | None] = GoalsParams
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "list goals",
        "check goals",
        "read a goal",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.goal_id: {"type": "integer", "description": "One goal's goal_id; left out, every goal is listed."},
        },
    }

    def get_summary(self) -> str:
        return "List the thread's goals or read one goal."

    def get_examples(self) -> list[str]:
        return [
            "what goals do I have?",
            "show my goals",
            "list the goals for this conversation",
            "what is the status of goal 1?",
            "show the details of goal 3",
            "have I set any goals in this thread?",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: GoalsParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        thread = chat_thread(mp.channel, mp.turn_id)
        if thread is None:
            return ToolResult.err(NOT_A_CHAT_THREAD, code="not-a-chat-thread")
        thread_id = cast("int", thread.id)
        if params.goal_id is not None:
            goal = Goal.in_thread(thread_id, params.goal_id)
            if goal is None:
                return ToolResult.err(f"No goal {params.goal_id} in this thread.", code="goal-not-found")
            user_id = mp.config.user_id
            return ToolResult.ok({
                **goal.to_dict(),
                "thread_id": thread.turn_id,
                "created_at": format_date(goal.created_at, user_id, fmt=LOCAL_ISO_FMT),
                "updated_at": format_date(goal.updated_at, user_id, fmt=LOCAL_ISO_FMT),
                "started_at": format_date(goal.started_at, user_id, fmt=LOCAL_ISO_FMT),
                "completed_at": format_date(goal.completed_at, user_id, fmt=LOCAL_ISO_FMT),
            })
        listed = [
            {"goal_id": goal.goal_id, "name": goal.name, "status": goal.status}
            for goal in Goal.for_thread(thread_id)
        ]
        if not listed:
            return ToolResult.ok(_NO_GOALS)
        return ToolResult.ok(listed)