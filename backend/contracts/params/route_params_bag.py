from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class RouteParamsBag(ParamBag):
    """``stops`` — list of stop names; ``by`` — transport mode; ``keep_order`` — keep the given order."""

    stops: list[str]
    by: str
    keep_order: bool

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        stops = cls.require_str_list(params, Keys.stops)
        if isinstance(stops, ToolResult):
            return stops
        by = cls.str_default(params, Keys.by, default="walk")
        if isinstance(by, ToolResult):
            return by
        keep_order = cls.bool_default(params, Keys.keep_order, default=False)
        if isinstance(keep_order, ToolResult):
            return keep_order
        return cls(stops=stops, by=by.strip(), keep_order=keep_order)
