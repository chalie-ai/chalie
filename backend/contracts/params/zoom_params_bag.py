from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag

_AREA_HINT = (
    "pass 'area' as {\"x\": 0, \"y\": 0, \"width\": 300, \"height\": 200} in pixels of "
    "the source image, or leave it out to scale the whole image."
)


@dataclass(frozen=True, slots=True)
class ZoomArea:

    x: int
    y: int
    width: int
    height: int


@dataclass(frozen=True, slots=True)
class ZoomParamsBag(ParamBag):
    """``image`` on disk, the optional pixel ``area`` to crop, ``size`` the output's longest side."""

    image: str
    area: ZoomArea | None
    size: int | None
    instructions: str | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        image = cls.require_str(params, Keys.image)
        if isinstance(image, ToolResult):
            return image
        size = cls.opt_int(params, Keys.size, lo=1)
        if isinstance(size, ToolResult):
            return size
        instructions = cls.opt_str(params, Keys.instructions)
        if isinstance(instructions, ToolResult):
            return instructions
        area = cls._area(params)
        if isinstance(area, ToolResult):
            return area
        return cls(image=image, area=area, size=size, instructions=instructions)

    @classmethod
    def _area(cls, params: dict[str, object]) -> ZoomArea | None | ToolResult:
        raw: object = params.get(Keys.area)
        if isinstance(raw, str):
            try:
                raw = json.loads(raw)
            except ValueError:
                return ToolResult.err(
                    "'area' must be an object, not text.",
                    code="bad-area",
                    hint=_AREA_HINT,
                )
        if raw is None:
            return None
        if not isinstance(raw, dict):
            return ToolResult.err(
                "'area' must be an object of x, y, width and height.",
                code="bad-area",
                hint=_AREA_HINT,
            )
        box: dict[str, int] = {}
        for field in ("x", "y", "width", "height"):
            value = raw.get(field)
            if isinstance(value, bool) or not isinstance(value, int):
                return ToolResult.err(
                    f"area '{field}' must be an integer.",
                    code="bad-area",
                    hint=_AREA_HINT,
                )
            box[field] = value
        if box["width"] <= 0 or box["height"] <= 0:
            return ToolResult.err(
                "area 'width' and 'height' must both be greater than zero.",
                code="bad-area",
                hint=_AREA_HINT,
            )
        return ZoomArea(x=box["x"], y=box["y"], width=box["width"], height=box["height"])
