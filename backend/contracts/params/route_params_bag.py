from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class RouteParamsBag(ParamBag):
    """``stops`` — required list of stop names; ``by`` — transport mode, defaults to 'walk'."""

    stops: list[str]
    by: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        stops = cls.require_str_list(params, Keys.stops)
        if isinstance(stops, ToolResult):
            return stops
        by = cls.str_default(params, Keys.by, default="walk")
        if isinstance(by, ToolResult):
            return by
        return cls(stops=stops, by=by.strip())
