from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class VisionNativeParamsBag(ParamBag):
    """``image`` — the absolute filepath of the picture handed to the seeing caller."""

    image: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        image = cls.require_str(params, Keys.image)
        if isinstance(image, ToolResult):
            return image
        return cls(image=image)


@dataclass(frozen=True, slots=True)
class VisionAgentParamsBag(ParamBag):
    """``image`` — the absolute filepath to read; ``instructions`` — the stripped
    natural-language question the vision agent answers."""

    image: str
    instructions: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        image = cls.require_str(params, Keys.image)
        if isinstance(image, ToolResult):
            return image
        instructions = cls.require_str(params, Keys.instructions)
        if isinstance(instructions, ToolResult):
            return instructions
        return cls(image=image, instructions=instructions)
