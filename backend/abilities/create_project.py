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
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import CreateProjectParams
from exceptions.exception import ProjectRefused
from models.project import Project
from services.project_service import ProjectService


class CreateProjectAbility(Ability[CreateProjectParams]):
    NAME: ClassVar[str] = "create_project"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = CreateProjectParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.name_,)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "create project",
        "new project",
        "make a project",
        "start a project",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.name_: {"type": "string", "description": "The project's name."},
            Keys.colour: {
                "type": "string",
                "enum": list(Project.COLOURS),
                "description": "One of the preset colours. Omitted, the next colour in rotation is used.",
            },
        },
        "required": [Keys.name_],
    }

    def get_summary(self) -> str:
        return "Create one of your projects, the labels chat threads are filed under."

    def get_examples(self) -> list[str]:
        return [
            "create a project for the garden rebuild",
            "make a new project called Gozo trip",
            "start a project for the taxes",
            "add a project for the house move",
            "set up a project for my reading list",
            "create a project named recipe box in green",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: CreateProjectParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        user_id = mp.config.user_id
        colour = params.colour
        if colour is None:
            colour = Project.COLOURS[len(Project.for_user(user_id)) % len(Project.COLOURS)]
        try:
            project = ProjectService.create(user_id, params.name, colour)
        except ProjectRefused as exc:
            return ToolResult.err(str(exc), code="project-refused")
        return ToolResult.ok(f"Project {project.name} created.")
