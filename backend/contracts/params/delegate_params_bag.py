from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class DelegateParamsBag(ParamBag):
    """The shared typed input contract of the single-input delegate tools."""

    instructions: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        instructions = cls.require_str(params, Keys.instructions)
        if isinstance(instructions, ToolResult):
            return instructions
        return cls(instructions=instructions)
