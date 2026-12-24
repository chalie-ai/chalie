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


@dataclass(frozen=True, slots=True)
class VideoEditParamsBag(ParamBag):
    """``video`` on disk and the lighter copy to make: ``fps``, ``size``, ``speed``, ``mute``; ``instructions`` — optional ask."""

    video: str
    fps: int | None
    size: int | None
    speed: float | None
    mute: bool
    instructions: str | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        video = cls.require_str(params, Keys.video)
        if isinstance(video, ToolResult):
            return video
        fps = cls.opt_int(params, Keys.fps, lo=1)
        if isinstance(fps, ToolResult):
            return fps
        size = cls.opt_int(params, Keys.size, lo=2)
        if isinstance(size, ToolResult):
            return size
        speed = cls._speed(params)
        if isinstance(speed, ToolResult):
            return speed
        mute = cls.bool_default(params, Keys.mute, default=False)
        if isinstance(mute, ToolResult):
            return mute
        instructions = cls.opt_str(params, Keys.instructions)
        if isinstance(instructions, ToolResult):
            return instructions
        if fps is None and size is None and speed is None and not mute:
            return ToolResult.err(
                "Give at least one of fps, size, speed or mute.",
                code="missing-params",
            )
        return cls(
            video=video,
            fps=fps,
            size=size,
            speed=speed,
            mute=mute,
            instructions=instructions,
        )

    @staticmethod
    def _speed(params: dict[str, object]) -> float | None | ToolResult:
        value = params.get(Keys.speed)
        if value is None:
            return None
        speed: float | None = None
        if isinstance(value, str):
            try:
                speed = float(value.strip())
            except ValueError:
                speed = None
        elif isinstance(value, (int, float)) and not isinstance(value, bool):
            speed = float(value)
        if speed is None or not math.isfinite(speed) or speed <= 0:
            return ToolResult.err(
                "'speed' must be a number greater than 0.",
                code="invalid-param",
            )
        return speed
