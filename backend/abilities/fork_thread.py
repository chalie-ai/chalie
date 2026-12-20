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
from abilities._thread_target import is_calling_thread, refused, target_thread
from abilities.list_threads import ListThreadsAbility
from configs.channels import UserConfig
from configs.enums.ability_category import AbilityCategory
from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import ForkThreadParams
from exceptions import ConflictError, NotFoundError
from models.thread import Thread
from services.thread_menu_service import ThreadMenuService


class ForkThreadAbility(Ability[ForkThreadParams]):
    NAME: ClassVar[str] = "fork_thread"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = ForkThreadParams
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "fork thread",
        "fork conversation",
        "copy a thread",
        "branch a thread",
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
        return "Fork one of your chat threads: a new thread carrying a copy of its transcript."

    def get_examples(self) -> list[str]:
        return [
            "fork the trip planning thread so I can try another route",
            "copy my garden conversation into a fresh thread",
            "fork this thread before we change direction",
            "branch the taxes chat into a new one",
            "make a fork of the deploy debugging thread",
            "start a copy of the recipe thread to tinker in",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ForkThreadParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        turn_id = target_thread(mp, params.thread_id)
        if isinstance(turn_id, ToolResult):
            return turn_id
        if is_calling_thread(mp, turn_id):
            try:
                ThreadMenuService.fork_after_turn(UserConfig(mp.config.user_id), turn_id)
            except (NotFoundError, ConflictError) as exc:
                return refused(exc, turn_id)
            return ToolResult.ok(
                "This thread will be forked as soon as this reply finishes; "
                "the copy will appear in the thread list."
            )
        try:
            forked = ThreadMenuService.fork(UserConfig(mp.config.user_id), turn_id)
        except (NotFoundError, ConflictError) as exc:
            return refused(exc, turn_id)
        row = Thread.of(Channel.USER, forked.turn_id)
        return ToolResult.ok({
            "thread_id": forked.turn_id,
            "summary": row.summary if row is not None else None,
        })
