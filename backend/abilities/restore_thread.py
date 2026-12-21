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
from abilities._thread_target import label, refused
from abilities.list_threads import ListThreadsAbility
from configs.channels import UserConfig
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import RestoreThreadParams
from exceptions import ConflictError, NotFoundError
from services.thread_menu_service import ThreadMenuService


class RestoreThreadAbility(Ability[RestoreThreadParams]):
    NAME: ClassVar[str] = "restore_thread"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = RestoreThreadParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.thread_id,)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "restore thread",
        "unarchive thread",
        "bring back an archived thread",
        "archived threads",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.thread_id: {
                "type": "integer",
                "description": (
                    f"The archived thread's thread_id, from {ListThreadsAbility.NAME} with archived set to true."
                ),
            },
        },
        "required": [Keys.thread_id],
    }

    def get_summary(self) -> str:
        return "Restore one of your archived chat threads to the thread list."

    def get_examples(self) -> list[str]:
        return [
            "restore the trip planning thread",
            "unarchive my archived garden conversation",
            "bring the taxes thread back to my thread list",
            "restore the archived deploy debugging thread",
            "put the recipe chat back in my list",
            "unarchive the thread about the fence project",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: RestoreThreadParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        try:
            ThreadMenuService.archive(UserConfig(mp.config.user_id), params.thread_id, False)
        except (NotFoundError, ConflictError) as exc:
            return refused(exc, params.thread_id)
        return ToolResult.ok(f"Thread {label(params.thread_id)} is restored to the thread list.")