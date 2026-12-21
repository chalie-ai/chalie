from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from configs.enums.swarm_role import SwarmRole
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class SwarmReviewParams(ParamBag):
    """Which review of a swarm turn to run."""

    role: SwarmRole

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(role := cls.require_str(params, Keys.role), ToolResult):
            return role
        if role not in SwarmRole:
            return ToolResult.err(f"Unknown role '{role}'.", code="invalid-role", valid=tuple(SwarmRole))
        return cls(role=SwarmRole(role))
