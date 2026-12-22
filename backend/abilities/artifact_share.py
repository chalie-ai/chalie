# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.artifact_name_params_bag import ArtifactNameParamsBag
from contracts.params.param_bag import ParamBag
from services.artifact_service import ArtifactService


class ArtifactShareAbility(Ability[ArtifactNameParamsBag]):
    """Render an existing artifact to the user as a chat card."""

    NAME: ClassVar[str] = "artifact_share"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.MEDIA
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.name_,)}
    PARAMS: ClassVar[type[ParamBag] | None] = ArtifactNameParamsBag
    CARD_OBJECT: ClassVar[tuple[str, ...]] = ("name",)

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "share artifact",
        "show artifact",
        "open artifact",
        "display html page",
    )

    def get_summary(self) -> str:
        return (
            "When calling this tool, if the supplied artifact exists it is "
            "rendered to the user."
        )

    def get_examples(self) -> list[str]:
        return [
            "show me the sales-report artifact",
            "share the dashboard you built",
            "open my weekly summary page",
            "let me see the artifact you just made",
            "display the recipe-list artifact",
            "pull up the invoice page",
        ]

    def get_search_tooltip(self) -> str:
        return "Share (show) artifact with the user"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.name_: {
                "type": "string",
                "description": (
                    "filepath (relative/absolute) or filename (with or without "
                    "extension) of the artifact"
                ),
            },
        },
        "required": [Keys.name_],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ArtifactNameParamsBag) -> ToolResult:
        artifact = ArtifactService.find(params.name)
        if artifact is None:
            return artifact_not_found()
        return ToolResult.ok(
            f"Showed artifact '{artifact.name}' to the user.",
            rich={"name": artifact.name, "url": f"/artifacts/{artifact.name}", "visibility": artifact.visibility},
        )


def artifact_not_found() -> ToolResult:
    return ToolResult.err(
        "artifact does not exist",
        code="artifact-not-found",
        hint="pass the name or path of an artifact that already exists, spelled exactly as it was created.",
    )
