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
from abilities._thread_target import project_target
from abilities.fork_thread import ForkThreadAbility
from abilities.message_thread import MessageThreadAbility, sender_role
from configs.channels import UserConfig
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import CreateThreadParams
from exceptions import NotFoundError, ThreadQueued
from services.thread_menu_service import ThreadMenuService


class CreateThreadAbility(Ability[CreateThreadParams]):
    NAME: ClassVar[str] = "create_thread"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = CreateThreadParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.message,)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "new thread",
        "start a new thread",
        "new session",
        "open a thread for",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.message: {"type": "string", "description": "The first message the new thread works on."},
            Keys.name_: {"type": "string", "description": "The new thread's name; without one it is titled from its first exchange."},
            Keys.project: {"type": "string", "description": "The project's name to file the new thread under."},
        },
        "required": [Keys.message],
    }

    def get_summary(self) -> str:
        return (
            f"Open a brand-new chat thread that starts working on its first message at once; "
            f"it can answer the thread that created it with {MessageThreadAbility.NAME}, "
            f"while {ForkThreadAbility.NAME} copies this thread's history into a new thread instead."
        )

    def get_examples(self) -> list[str]:
        return [
            "start a new thread to work on the invoice scan",
            "open a fresh thread for the trip packing list",
            "create a new session for the garden photos",
            "open a new thread named Recipe box for the meal plans",
            "start a new thread under the taxes project for the 1099 chase",
            "spin up a new conversation to draft the launch announcement",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: CreateThreadParams) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        if self.tool_call_id is None:
            raise RuntimeError(f"{self.NAME}: {mp.channel} turn {mp.turn_id} ran it without a tool_calls row")
        target = project_target(mp.config.user_id, params.project)
        if isinstance(target, ToolResult):
            return target
        project_id, _ = target
        try:
            new_id, stored_name = ThreadMenuService.create(
                UserConfig(mp.config.user_id), params.message,
                sender_role(mp.channel, mp.turn_id), params.name, project_id,
                self.tool_call_id,
            )
        except ThreadQueued:
            return ToolResult.err(
                f"The message was queued and will open its new thread shortly; "
                f"do not call {self.NAME} again for it.",
                code="thread-queued",
            )
        except ValueError as exc:
            return ToolResult.err(str(exc), code="invalid-name")
        except NotFoundError as exc:
            return ToolResult.err(str(exc), code="project-not-found")
        return ToolResult.ok({"thread_id": new_id, "summary": stored_name})


THREAD_TOOLS: tuple[str, ...] = (MessageThreadAbility.NAME, CreateThreadAbility.NAME)