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
from abilities.artifact_share import artifact_not_found
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.artifact_modify_params_bag import ACTIONS, DELETE, SET_PRIVATE, SET_PUBLIC, ArtifactModifyParamsBag
from contracts.params.param_bag import ParamBag
from services.artifact_service import PRIVATE, PUBLIC, ArtifactService


class ArtifactModifyAbility(Ability[ArtifactModifyParamsBag]):
    """Change an artifact's visibility, or delete it for good."""

    NAME: ClassVar[str] = "artifact_modify"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.FILE_OPERATIONS
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        SET_PUBLIC: (Keys.name_,),
        SET_PRIVATE: (Keys.name_,),
        DELETE: (Keys.name_,),
    }
    PARAMS: ClassVar[type[ParamBag] | None] = ArtifactModifyParamsBag

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "make artifact public",
        "unshare artifact",
        "hide artifact",
        "delete artifact",
    )

    def get_summary(self) -> str:
        return "Change the visibility of an artifact and/or delete an artifact."

    def get_examples(self) -> list[str]:
        return [
            "make the sales-report artifact public",
            "share the dashboard page with anyone who has the link",
            "set the weekly summary back to private",
            "hide the draft artifact",
            "delete the old invoice artifact",
            "remove the recipe-list page for good",
        ]

    def get_search_tooltip(self) -> str:
        return "Modify the properties of an artifact"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {
                "type": "string",
                "enum": list(ACTIONS),
                "description": (
                    "set_public: move the artifact from the private folder to "
                    "public. set_private: move it from the public folder back to "
                    "private. delete: delete the artifact (hard delete)."
                ),
            },
            Keys.name_: {
                "type": "string",
                "description": (
                    "filepath (relative/absolute) or filename (with or without "
                    "extension) of the artifact"
                ),
            },
        },
        "required": [Keys.action, Keys.name_],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ArtifactModifyParamsBag) -> ToolResult:
        if params.action == DELETE:
            artifact = ArtifactService.find(params.name)
            if artifact is None or not ArtifactService.delete(artifact.name):
                return artifact_not_found()
            return ToolResult.ok(f"Artifact '{artifact.name}' deleted.")
        visibility = PUBLIC if params.action == SET_PUBLIC else PRIVATE
        artifact = ArtifactService.set_visibility(params.name, visibility)
        if artifact is None:
            return artifact_not_found()
        return ToolResult.ok(f"Artifact '{artifact.name}' is now {artifact.visibility}.")
