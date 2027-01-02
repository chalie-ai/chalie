from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from configs.enums.travel_mode import TravelMode
from contracts.params.param_bag import ParamBag

STEP_FIELDS = {
    "start": (Keys.location, Keys.fixed_end, Keys.by, Keys.keep_order, Keys.stop_minutes, Keys.minutes_available),
    "end": (Keys.location, Keys.stop_minutes),
    "add": (Keys.location, Keys.stop_minutes),
    "remove": (Keys.position,),
    "replace": (Keys.position, Keys.location, Keys.stop_minutes),
    "show": (),
}


@dataclass(frozen=True, slots=True)
class RouteParamsBag(ParamBag):
    """One edit to the current route or a request to show it."""

    step: str
    location: str | None
    position: int | None
    stop_minutes: int | None
    by: TravelMode
    fixed_end: bool
    keep_order: bool
    minutes_available: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        step = cls.require_str(params, Keys.step)
        if isinstance(step, ToolResult):
            return step
        if step not in STEP_FIELDS:
            return ToolResult.err("Unknown route step.", code="invalid-step", valid=tuple(STEP_FIELDS))
        unexpected = params.keys() - {Keys.step, *STEP_FIELDS[step]}
        if unexpected:
            return ToolResult.err(
                f"Unexpected for {step}: {', '.join(sorted(unexpected))}.",
                code="invalid-param",
                valid=STEP_FIELDS[step],
            )
        location = (
            cls.require_str(params, Keys.location)
            if step in ("start", "end", "add") or Keys.location in params else None
        )
        if isinstance(location, ToolResult):
            return location
        position = cls.require_int(params, Keys.position, lo=1) if step in ("remove", "replace") else None
        if isinstance(position, ToolResult):
            return position
        minutes = cls.opt_int(params, Keys.stop_minutes, lo=0)
        if isinstance(minutes, ToolResult):
            return minutes
        if step == "replace" and location is None and minutes is None:
            return ToolResult.err("Give a location or stop_minutes to replace.", code="missing-params")
        mode = cls.str_default(params, Keys.by, default="walk")
        if isinstance(mode, ToolResult):
            return mode
        try:
            by = TravelMode(mode.strip().lower())
        except ValueError:
            return ToolResult.err(
                "'by' must be walk, cycle or drive.",
                code="invalid-by",
                valid=tuple(member.value for member in TravelMode),
            )
        if step == "start" and Keys.fixed_end not in params:
            return cls._missing(params, Keys.fixed_end)
        fixed_end = params.get(Keys.fixed_end, False)
        if not isinstance(fixed_end, bool):
            return ToolResult.err("'fixed_end' must be a boolean.", code="invalid-param")
        keep_order = cls.bool_default(params, Keys.keep_order, default=False)
        if isinstance(keep_order, ToolResult):
            return keep_order
        available = cls.opt_int(params, Keys.minutes_available, lo=1)
        if isinstance(available, ToolResult):
            return available
        return cls(step, location, position, minutes, by, fixed_end, keep_order, available)
