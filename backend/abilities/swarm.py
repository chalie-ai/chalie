from __future__ import annotations

from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.swarm_params_bag import SwarmParams


class SwarmAbility(Ability[SwarmParams]):
    """Registers the task the user gave in a thread set to the swarm thinking level."""

    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "swarm"
    PARAMS: ClassVar[type[ParamBag] | None] = SwarmParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.task, Keys.definition_of_done)}

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.task: {"type": "string", "description": "What the user asked for, in detail"},
            Keys.definition_of_done: {
                "type": "string",
                "description": "What the finished result looks like, briefly",
            },
            Keys.handover: {
                "type": "string",
                "description": "Key files altered or worked with, or the work done so far and its current state",
            },
        },
        "required": [Keys.task, Keys.definition_of_done],
    }

    def get_summary(self) -> str:
        return "Register or update the task the user gave you."

    def get_examples(self) -> list[str]:
        return [
            "internal: register the task the user just described",
            "internal: update the task after the user adjusted it",
            "internal: update the definition of done",
            "internal: register the task before starting the work",
            "internal: hand over the finished work for review",
            "internal: record the files worked on and their current state",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: SwarmParams) -> ToolResult:
        return ToolResult.ok("Task registered.")
