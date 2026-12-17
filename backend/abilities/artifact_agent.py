# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from abilities._delegate import DelegateAbility
from abilities._result import ToolResult
from abilities.artifact_share import ArtifactShareAbility
from configs.channels.artifact_agent import ArtifactAgentConfig
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.artifact_params_bag import ArtifactParamsBag
from contracts.params.param_bag import ParamBag
from services.artifact_service import ArtifactService

if TYPE_CHECKING:
    from services.processor_config import ProcessorConfig


class ArtifactAgentAbility(DelegateAbility[ArtifactParamsBag]):
    """Subagent that writes or edits a single artifact HTML file, then shares it
    with the user automatically."""

    NAME: ClassVar[str] = "artifact_agent"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.name_, Keys.prompt)}
    PARAMS: ClassVar[type[ParamBag] | None] = ArtifactParamsBag

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "artifact", "html page", "interactive page", "dashboard", "share document",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.name_: {
                "type": "string",
                "description": (
                    "filepath (relative/absolute) or filename (with or without "
                    "extension) of the artifact. If it doesn't exist a new one is "
                    "created"
                ),
            },
            Keys.prompt: {
                "type": "string",
                "description": (
                    "Describe in detail what you want inside the artifact, or how "
                    "it should be changed"
                ),
            },
        },
        "required": [Keys.name_, Keys.prompt],
    }

    def get_search_tooltip(self) -> str:
        return "Create/Edit an artifact"

    def get_summary(self) -> str:
        return "Create/Modify an artifact so that it can be shared with the user."

    def get_examples(self) -> list[str]:
        return [
            "create an artifact that shows my week of steps as a chart",
            "edit the artifact 'sales-report' to add the new quarter",
            "build an artifact with a checklist of these tasks",
            "turn this summary into a shareable html page",
            "make an artifact explaining how this script works",
            "rewrite the artifact so it reads well on a phone",
        ]

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    @classmethod
    def child_config(cls, caller: "ProcessorConfig") -> ArtifactAgentConfig:
        return ArtifactAgentConfig(caller.user_id, caller.policy_channel)

    def run(self, params: ArtifactParamsBag) -> ToolResult:
        try:
            name = ArtifactService.name_of(params.name)
        except ValueError:
            return ToolResult.err(
                "invalid artifact name",
                code="invalid-artifact-name",
                hint=(
                    "pass a filename of letters, digits, dots, dashes and underscores "
                    "starting with a letter or digit, at most 100 characters, with or "
                    "without the .html extension."
                ),
            )
        ArtifactService.create_if_missing(name)
        return self.delegate(
            params.prompt,
            hint="Narrow the prompt to one part of the artifact, or restate the result you want, then retry.",
        )

    def answer_follow_on(self, params: dict[str, object]) -> tuple[str, dict[str, object]]:
        """Invoked by delegate() and reply_follow_on to share the artifact after its answer."""
        return (ArtifactShareAbility.NAME, {Keys.name_: params[Keys.name_]})
