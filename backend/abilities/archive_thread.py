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
from abilities._thread_target import is_calling_thread, label, refused, target_thread
from abilities.list_threads import ListThreadsAbility
from configs.channels import UserConfig
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import ArchiveThreadParams
from exceptions import ConflictError, NotFoundError
from services.thread_menu_service import ThreadMenuService


class ArchiveThreadAbility(Ability[ArchiveThreadParams]):
    NAME: ClassVar[str] = "archive_thread"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = ArchiveThreadParams
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "archive thread",
        "archive conversation",
        "hide a thread",
        "archive a session",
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
        },
    }

    def get_summary(self) -> str:
        return "Archive one of your chat threads; it leaves the thread list until the person restores it."

    def get_examples(self) -> list[str]:
        return [
            "archive the trip planning thread",
            "tidy away my finished garden conversation",
            "archive this thread, I'm done with it",
            "put the taxes thread out of my list",
            "archive the old recipe chat",
            "hide the thread about the deploy from the list",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ArchiveThreadParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        turn_id = target_thread(mp, params.thread_id)
        if isinstance(turn_id, ToolResult):
            return turn_id
        calling = is_calling_thread(mp, turn_id)
        try:
            if calling:
                ThreadMenuService.archive_after_turn(UserConfig(mp.config.user_id), turn_id)
            else:
                ThreadMenuService.archive(UserConfig(mp.config.user_id), turn_id, True)
        except (NotFoundError, ConflictError) as exc:
            return refused(exc, turn_id)
        if calling:
            return ToolResult.ok("This thread will be archived as soon as this reply finishes.")
        return ToolResult.ok(f"Thread {label(turn_id)} is archived.")
