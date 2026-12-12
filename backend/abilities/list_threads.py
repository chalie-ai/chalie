# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""ListThreadsAbility — the person's chat threads that are not archived.

Newest first, each as its ``thread_id`` (the thread's ``turn_id`` on the
person's channel) and its ``summary`` (``None`` while nothing has named it). The
chat reads it to pick the thread a ``message_thread`` message goes to.
"""

from __future__ import annotations

from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.channels import Channel
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import ListThreadsParams
from models.thread import Thread

_NO_THREADS = "You have no threads"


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

    _PARAMETERS: ClassVar[dict[str, object]] = {"type": "object", "properties": {}}

    def get_summary(self) -> str:
        return "List your chat threads that are not archived, each with its thread_id and summary."

    def get_examples(self) -> list[str]:
        return [
            "which other conversations do I have going?",
            "list my chat threads",
            "what am I working on in my other sessions?",
            "find the thread_id of the trip planning chat",
            "send this to the conversation about the garden",
            "show me the titles of my open threads",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ListThreadsParams) -> ToolResult:
        listed = [
            {"thread_id": thread.turn_id, "summary": thread.summary}
            for thread in Thread.filter("channel", Channel.USER)
            .filter("archived", 0)
            .order_by("turn_id DESC")
            .get()
        ]
        if not listed:
            return ToolResult.ok(_NO_THREADS)
        return ToolResult.ok(listed)
