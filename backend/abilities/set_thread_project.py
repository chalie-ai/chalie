# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities._thread_target import label, refused, target_thread
from abilities.create_project import CreateProjectAbility
from abilities.list_threads import ListThreadsAbility
from configs.channels import UserConfig
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import SetThreadProjectParams
from exceptions import ConflictError, NotFoundError
from models.project import Project
from services.thread_menu_service import ThreadMenuService


class SetThreadProjectAbility(Ability[SetThreadProjectParams]):
    NAME: ClassVar[str] = "set_thread_project"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = SetThreadProjectParams
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "file thread under project",
        "move thread to project",
        "thread project",
        "organise threads into projects",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.thread_id: {
                "type": "integer",
                "description": (
                    f"The thread's thread_id, from {ListThreadsAbility.NAME}. Omit to mean the thread this turn runs in — "
                    "only on the chat channel; on any other channel it is required."
                ),
            },
            Keys.project: {
                "type": "string",
                "description": "The project's name. An empty string or omission files the thread under no project.",
            },
        },
    }

    def get_summary(self) -> str:
        return "File one of your chat threads under one of your projects, or under none."

    def get_examples(self) -> list[str]:
        return [
            "file the trip planning thread under my Gozo project",
            "move the taxes conversation into the taxes project",
            "put this thread under the garden project",
            "file the recipe thread under no project",
            "organise the deploy chat under the infrastructure project",
            "take the holiday thread out of its project",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: SetThreadProjectParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        turn_id = target_thread(mp, params.thread_id)
        if isinstance(turn_id, ToolResult):
            return turn_id
        wanted = (params.project or "").strip()
        project_id: int | None = None
        project_name = ""
        if wanted:
            projects = Project.for_user(mp.config.user_id)
            match = next((p for p in projects if p.name.strip() == wanted), None)
            if match is None:
                match = next(
                    (p for p in projects if p.name.strip().lower() == wanted.lower()), None
                )
            if match is None:
                listed = ", ".join(p.name for p in projects) or "none yet"
                return ToolResult.err(
                    f"No project named {wanted}. Your projects: {listed}. "
                    f"Create one with {CreateProjectAbility.NAME}.",
                    code="project-not-found",
                )
            project_id = cast("int", match.id)
            project_name = match.name
        try:
            ThreadMenuService.set_project(UserConfig(mp.config.user_id), turn_id, project_id)
        except (NotFoundError, ConflictError) as exc:
            return refused(exc, turn_id)
        if project_id is None:
            return ToolResult.ok(f"Thread {label(turn_id)} is no longer filed under a project.")
        return ToolResult.ok(f"Thread {label(turn_id)} is filed under {project_name}.")
