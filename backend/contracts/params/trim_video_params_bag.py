# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


def _seconds_of(value: object) -> float | None:
    parts = value.split(":") if isinstance(value, str) else [value]
    if len(parts) > 3:
        return None
    seconds = 0.0
    for part in parts:
        unit = ParamBag.finite(part)
        if unit is None or unit < 0:
            return None
        seconds = seconds * 60 + unit
    return seconds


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
