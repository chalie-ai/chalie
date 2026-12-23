from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class SkillParamsBag(ParamBag):
    """Typed input of ``skill``: the name of the skill to read."""

    name: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        """Invoked by DispatchService._run, through ability.PARAMS."""
        name = cls.require_str(params, Keys.name_)
        if isinstance(name, ToolResult):
            return name
        return cls(name=name)
