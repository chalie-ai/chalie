from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class ArtifactParamsBag(ParamBag):
    """``name`` — the artifact's filepath or filename; ``prompt`` — what the
    artifact must contain, or how it must change."""

    name: str
    prompt: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        name = cls.require_str(params, Keys.name_)
        if isinstance(name, ToolResult):
            return name

        prompt = cls.require_str(params, Keys.prompt)
        if isinstance(prompt, ToolResult):
            return prompt

        return cls(name=name, prompt=prompt)
