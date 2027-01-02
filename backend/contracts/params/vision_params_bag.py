from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class VisionParamsBag(ParamBag):
    """``image`` — the filepath handed to the vision tool; ``instructions`` — the
    natural-language question the vision agent answers."""

    image: str
    instructions: str = ""

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        image = cls.require_str(params, Keys.image)
        if isinstance(image, ToolResult):
            return image
        instructions = cls.str_default(params, Keys.instructions, default="")
        if isinstance(instructions, ToolResult):
            return instructions
        return cls(image=image, instructions=instructions)
