from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class ArtifactNameParamsBag(ParamBag):
    """``name`` — filepath (relative/absolute) or filename (with or without
    extension) of the artifact; required."""

    name: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        name = cls.require_str(params, Keys.name_)
        if isinstance(name, ToolResult):
            return name
        return cls(name=name)
