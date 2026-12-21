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
from abilities._thread_target import refused, target_thread
from abilities.list_threads import ListThreadsAbility
from configs.channels import UserConfig
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import RenameThreadParams
from exceptions import ConflictError, NotFoundError
from services.thread_menu_service import ThreadMenuService


class RenameThreadAbility(Ability[RenameThreadParams]):
    NAME: ClassVar[str] = "rename_thread"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = RenameThreadParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.name_,)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "rename thread",
        "rename conversation",
        "change a thread's name",
        "title a thread",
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
            Keys.name_: {"type": "string", "description": "The thread's new name."},
        },
        "required": [Keys.name_],
    }

    def get_summary(self) -> str:
        return "Rename one of your chat threads."

    def get_examples(self) -> list[str]:
        return [
            "rename the trip planning thread to Gozo hotel plans",
            "call my other conversation the fence project",
            "give the taxes thread a proper name",
            "rename this thread to the garden rebuild",
            "change the deploy debugging thread's title",
            "put a name on the recipe thread",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: RenameThreadParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        turn_id = target_thread(mp, params.thread_id)
        if isinstance(turn_id, ToolResult):
            return turn_id
        try:
            name = ThreadMenuService.rename(UserConfig(mp.config.user_id), turn_id, params.name)
        except (NotFoundError, ConflictError, ValueError) as exc:
            return refused(exc, turn_id)
        return ToolResult.ok(f"Thread #{turn_id} is now named {name}.")
