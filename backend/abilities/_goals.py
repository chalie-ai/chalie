# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from abc import ABC
from typing import cast

from abilities._ability import Ability, B
from abilities._result import ToolResult
from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from models.goal import Goal
from models.thread import Thread


class GoalAbility(Ability[B], ABC):
    """A tool that works on the goals of the chat thread it is called in."""

    def thread(self) -> Thread | ToolResult:
        thread = self.bound().goal_thread()
        if thread is None:
            return ToolResult.err("Goals belong to chat threads; this turn is not on one.", code="not-a-chat-thread")
        return thread

    def reviewing(self, goal_id: int) -> bool:
        mp = self.bound()
        return mp.channel == Channel.DELEGATE_GOAL_CRITIC and goal_id == mp.metadata.get(Keys.goal_id)

    def goal(self, goal_id: int) -> Goal | ToolResult:
        if self.reviewing(goal_id) and (reviewed := Goal.get(goal_id)) is not None:
            return reviewed
        if isinstance(thread := self.thread(), ToolResult):
            return thread
        goal = Goal.in_thread(cast("int", thread.id), goal_id)
        if goal is None:
            return ToolResult.err(f"No goal {goal_id} in this thread.", code="goal-not-found")
        return goal
