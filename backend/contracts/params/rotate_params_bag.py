from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class RotateParamsBag(ParamBag):
    """``image`` — a path on disk; ``degrees`` — the clockwise turn; ``instructions`` — optional ask."""

    image: str
    degrees: float
    instructions: str | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        image = cls.require_str(params, Keys.image)
        if isinstance(image, ToolResult):
            return image
        degrees = cls._degrees(params)
        if isinstance(degrees, ToolResult):
            return degrees
        instructions = cls.opt_str(params, Keys.instructions)
        if isinstance(instructions, ToolResult):
            return instructions
        return cls(image=image, degrees=degrees, instructions=instructions)

    @classmethod
    def _degrees(cls, params: dict[str, object]) -> float | ToolResult:
        value = params.get(Keys.degrees)
        if value is None:
            return cls._missing(params, Keys.degrees)
        number: object = value
        if isinstance(number, str):
            try:
                number = float(number.strip())
            except ValueError:
                number = None
        if isinstance(number, bool) or not isinstance(number, (int, float)):
            return ToolResult.err(
                f"'degrees' must be a number of degrees, got {value!r}.",
                code="invalid-param",
                hint="pass 'degrees' as a positive number to turn the image clockwise.",
            )
        return float(number)
