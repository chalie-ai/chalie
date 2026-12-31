from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from configs.enums.travel_mode import TravelMode
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class RouteParamsBag(ParamBag):
    """``stops`` — list of stop names; ``by`` — transport mode; ``keep_order`` — keep the given order;
    ``stop_minutes`` — minutes at each stop; ``minutes_available`` — time the user has."""

    stops: list[str]
    by: TravelMode
    keep_order: bool
    stop_minutes: list[int]
    minutes_available: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        stops = cls.require_str_list(params, Keys.stops)
        if isinstance(stops, ToolResult):
            return stops
        if len(stops) < 2:
            return ToolResult.err(
                "A route needs at least 2 stops.",
                code="too-few-stops",
                hint="use 'here' for the user's location",
            )
        by = cls.str_default(params, Keys.by, default="walk")
        if isinstance(by, ToolResult):
            return by
        try:
            mode = TravelMode(by.strip().lower())
        except ValueError:
            return ToolResult.err(
                "'by' must be walk, cycle or drive.",
                code="invalid-by",
                valid=tuple(member.value for member in TravelMode),
            )
        keep_order = cls.bool_default(params, Keys.keep_order, default=False)
        if isinstance(keep_order, ToolResult):
            return keep_order
        stop_minutes = params.get(Keys.stop_minutes) or []
        if (
            not isinstance(stop_minutes, list)
            or (stop_minutes and len(stop_minutes) != len(stops))
            or any(type(item) is not int or item < 0 for item in stop_minutes)
        ):
            return ToolResult.err(
                "'stop_minutes' must be a list of whole minutes.",
                code="invalid-param",
                hint="give one number per stop",
            )
        minutes_available = cls.opt_int(params, Keys.minutes_available, lo=1)
        if isinstance(minutes_available, ToolResult):
            return minutes_available
        return cls(
            stops=stops,
            by=mode,
            keep_order=keep_order,
            stop_minutes=stop_minutes,
            minutes_available=minutes_available,
        )
