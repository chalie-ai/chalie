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
from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import ListThreadsParams
from models.thread import Thread

_NO_THREADS = "You have no threads"
_NO_ARCHIVED_THREADS = "You have no archived threads"


class ListThreadsAbility(Ability[ListThreadsParams]):
    NAME: ClassVar[str] = "list_threads"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = ListThreadsParams
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "list threads",
        "other threads",
        "message another thread",
        "other sessions",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.archived: {
                "type": "boolean",
                "description": "Set true to list your archived chat threads instead. Defaults to false.",
                "default": False,
            },
        },
    }

    def get_summary(self) -> str:
        return "List your chat threads that are not archived, each with its thread_id and summary; set archived to list your archived threads instead."

    def get_examples(self) -> list[str]:
        return [
            "which other conversations do I have going?",
            "list my chat threads",
            "what am I working on in my other sessions?",
            "find the thread_id of the trip planning chat",
            "send this to the conversation about the garden",
            "show me the titles of my open threads",
            "which threads did I archive?",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ListThreadsParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        listed = [
            {"thread_id": thread.turn_id, "summary": thread.summary}
            for thread in Thread.filter("channel", Channel.USER)
            .filter("user_id", mp.config.user_id)
            .filter("archived", 1 if params.archived else 0)
            .order_by("turn_id DESC")
            .get()
        ]
        if not listed:
            return ToolResult.ok(_NO_ARCHIVED_THREADS if params.archived else _NO_THREADS)
        return ToolResult.ok(listed)
