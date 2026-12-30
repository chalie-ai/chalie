# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from contracts.params.param_bag import ParamBag

_STATUSES = tuple(status.value for status in PlanTaskStatus)


@dataclass(frozen=True, slots=True)
class SetGoalParams(ParamBag):
    """``name`` — the goal's short name; ``description`` — what the user wants achieved."""

    name: str
    description: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(name := cls.require_str(params, Keys.name_), ToolResult):
            return name
        if isinstance(description := cls.require_str(params, Keys.description), ToolResult):
            return description
        return cls(name=name, description=description)


@dataclass(frozen=True, slots=True)
class GoalStatusParams(ParamBag):
    """``goal_id`` — the goal to move; ``status`` — its new status."""

    goal_id: int
    status: PlanTaskStatus

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(goal_id := cls.require_int(params, Keys.goal_id, lo=1), ToolResult):
            return goal_id
        status = PlanTaskStatus.parse(params.get(Keys.status))
        if status is None:
            return ToolResult.err(
                f"Unknown status: {params.get(Keys.status)!r}.", code="invalid-status", valid=_STATUSES,
            )
        return cls(goal_id=goal_id, status=status)


@dataclass(frozen=True, slots=True)
class GoalCriticParams(ParamBag):
    """``goal_id`` — the goal the critic reviews."""

    goal_id: int

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(goal_id := cls.require_int(params, Keys.goal_id, lo=1), ToolResult):
            return goal_id
        return cls(goal_id=goal_id)


@dataclass(frozen=True, slots=True)
class GoalsParams(ParamBag):
    """``goal_id`` — one goal's full row; left out, every goal of the thread."""

    goal_id: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        goal_id = cls.opt_int(params, Keys.goal_id, lo=1)
        if isinstance(goal_id, ToolResult):
            return goal_id
        return cls(goal_id=goal_id)