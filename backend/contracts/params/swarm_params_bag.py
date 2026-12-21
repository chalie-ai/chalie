from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class SwarmParams(ParamBag):
    """The user's task, what finishing it looks like, and the work handed over so far."""

    task: str
    definition_of_done: str
    handover: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(task := cls.require_str(params, Keys.task), ToolResult):
            return task
        if isinstance(definition_of_done := cls.require_str(params, Keys.definition_of_done), ToolResult):
            return definition_of_done
        if isinstance(handover := cls.str_default(params, Keys.handover, default=""), ToolResult):
            return handover
        return cls(task=task, definition_of_done=definition_of_done, handover=handover)
