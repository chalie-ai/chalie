# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


def _units_from_str(value: str) -> list[float] | None:
    parts = value.strip().split(":")
    if not 1 <= len(parts) <= 3:
        return None
    units: list[float] = []
    for part in parts:
        try:
            unit = float(part)
        except ValueError:
            return None
        if unit < 0:
            return None
        units.append(unit)
    return units


def _seconds_of(value: object) -> float | None:
    if isinstance(value, str):
        units = _units_from_str(value)
        if units is None:
            return None
    elif isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    else:
        units = [float(value)]
    seconds = 0.0
    for unit in units:
        seconds = seconds * 60 + unit
    return seconds if 0 <= seconds < math.inf else None


@dataclass(frozen=True, slots=True)
class TrimVideoParamsBag(ParamBag):
    """``video`` on disk, ``start`` and ``end`` in seconds, ``instructions`` — optional ask."""

    video: str
    start: float
    end: float
    instructions: str | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        video = cls.require_str(params, Keys.video)
        if isinstance(video, ToolResult):
            return video
        start = cls._seconds(params, Keys.start)
        if isinstance(start, ToolResult):
            return start
        end = cls._seconds(params, Keys.end)
        if isinstance(end, ToolResult):
            return end
        instructions = cls.opt_str(params, Keys.instructions)
        if isinstance(instructions, ToolResult):
            return instructions
        if end <= start:
            return ToolResult.err("end must be after start", code="bad-range")
        return cls(video=video, start=start, end=end, instructions=instructions)

    @classmethod
    def _seconds(cls, params: dict[str, object], key: str) -> float | ToolResult:
        value = params.get(key)
        if value is None:
            return cls._missing(params, key)
        seconds = _seconds_of(value)
        if seconds is None:
            return ToolResult.err(
                f"'{key}' must be seconds, mm:ss or hh:mm:ss.",
                code="invalid-param",
            )
        return seconds
