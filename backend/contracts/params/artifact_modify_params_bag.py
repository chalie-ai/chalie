from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag

SET_PUBLIC = "set_public"
SET_PRIVATE = "set_private"
DELETE = "delete"
ACTIONS = (SET_PUBLIC, SET_PRIVATE, DELETE)


@dataclass(frozen=True, slots=True)
class ArtifactModifyParamsBag(ParamBag):
    """``name`` — the artifact's filepath or filename; ``action`` — one of
    ``set_public``, ``set_private`` or ``delete``."""

    name: str
    action: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        name = cls.require_str(params, Keys.name_)
        if isinstance(name, ToolResult):
            return name

        action = cls.require_str(params, Keys.action)
        if isinstance(action, ToolResult):
            return action
        if action not in ACTIONS:
            return ToolResult.err(
                f"Unknown artifact_modify action: {action!r}.",
                code="unknown-action",
                valid=ACTIONS,
            )

        return cls(name=name, action=action)
