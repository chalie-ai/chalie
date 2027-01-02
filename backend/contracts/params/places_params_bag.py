from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class PlacesParamsBag(ParamBag):
    """``kind`` — required place category, lower-case with '_' for spaces; ``near`` — area name, 'here' when missing or blank."""

    kind: str
    near: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        kind = cls.require_str(params, Keys.kind)
        if isinstance(kind, ToolResult):
            return kind
        near = cls.str_default(params, Keys.near, default="here")
        if isinstance(near, ToolResult):
            return near
        near = near.strip()
        return cls(kind=kind.lower().replace(" ", "_"), near=near or "here")
