# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from abilities._delegate import DelegateAbility
from abilities.web_fetch import WebFetchAbility
from configs.enums.param_key import Keys
from abilities._result import ToolResult
from configs.channels.browser_agent import BrowserAgentConfig
from contracts.params.param_bag import ParamBag
from contracts.params.delegate_params_bag import DelegateParamsBag
from configs.enums.ability_category import AbilityCategory


if TYPE_CHECKING:
    from services.processor_config import ProcessorConfig


class BrowserAgentAbility(DelegateAbility[DelegateParamsBag]):
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("browse web", "visit website", "interactive browsing")
    NAME: ClassVar[str] = "browser_agent"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE
    FOLLOW_UP_TOOLS: ClassVar[tuple[str, ...]] = (WebFetchAbility.NAME,)

    def get_summary(self) -> str:
        return (
            "Spawn a browsing agent with full web browser control to "
            "perform an action on one or more websites. It drives a real browser — "
            "rendering pages, filling forms, navigating multi-step flows — and "
            "inspects screenshots with its own vision. Screenshots are saved as "
            "image files whose path any vision tool can view later. Use for acting "
            "on a specific site — not for general lookups. Give it one narrow, "
            "concrete goal; start one per task for different tasks on the "
            "same site rather than handing one agent a broad, generic goal."
        )

    def get_examples(self) -> list[str]:
        return [
            "browse this site and book the earliest available appointment",
            "log into my account on this page and read my current balance",
            "navigate this multi-step checkout and tell me the final total",
            "open the dashboard and extract the table after it finishes loading",
            "click through this cookie banner and read the article behind it",
            "fill in this web form with my details and submit it",
            "step through this site's signup flow and report where it fails",
            "take a screenshot of this page and tell me what it shows",
        ]

    def get_search_tooltip(self) -> str:
        return "delegate an interactive web-browsing task"

    def get_follow_up(self, tr: ToolResult) -> str:
        return f"To get a full textual version of this page call the `{WebFetchAbility.NAME}` tool."

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.instructions: {
                "type": "string",
                "description": (
                    "What to accomplish in the browser. Include everything the "
                    "answer needs — e.g. 'take a screenshot of the page and "
                    "describe what it shows', not just 'screenshot the page'."
                ),
            },
        },
        "required": [Keys.instructions],
    }

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.instructions,)}

    PARAMS: ClassVar[type[ParamBag] | None] = DelegateParamsBag

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    @classmethod
    def child_config(cls, caller: "ProcessorConfig") -> BrowserAgentConfig:
        return BrowserAgentConfig(caller.user_id, caller.policy_channel)

    def run(self, params: DelegateParamsBag) -> ToolResult:
        return self.delegate(
            params.instructions,
            hint="Restate the goal more concretely or break it into steps, then retry.",
        )
