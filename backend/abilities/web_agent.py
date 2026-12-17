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
from configs.enums.param_key import Keys
from abilities._result import ToolResult
from configs.channels.web_agent import WebAgentConfig
from contracts.params.param_bag import ParamBag
from contracts.params.delegate_params_bag import DelegateParamsBag
from configs.enums.ability_category import AbilityCategory


if TYPE_CHECKING:
    from services.processor_config import ProcessorConfig


class WebAgentAbility(DelegateAbility[DelegateParamsBag]):
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("search web", "search the web", "internet search", "google")
    NAME: ClassVar[str] = "web_agent"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    def get_summary(self) -> str:
        return (
            "Research something online using various search engines. A focused agent "
            "runs the searches, reads the best sources, and returns a grounded "
            "synthesis with citations. Use for looking things up — not for "
            "interacting with a specific page."
        )

    def get_examples(self) -> list[str]:
        return [
            "search the web for the latest news on AI regulation",
            "find out what the current consensus is on intermittent fasting",
            "research the best practices for Postgres connection pooling",
            "look up recent reviews of the new Framework laptop",
            "what are the latest developments in fusion energy",
            "find current pricing for AWS Lambda vs Cloudflare Workers",
            "search for documentation on the Stripe webhooks API",
            "what happened in the latest SpaceX Starship test flight",
        ]

    def get_search_tooltip(self) -> str:
        return "delegate a focused web search"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.instructions: {
                "type": "string",
                "description": "What to research on the web.",
            },
        },
        "required": [Keys.instructions],
    }

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.instructions,)}

    PARAMS: ClassVar[type[ParamBag] | None] = DelegateParamsBag

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    @classmethod
    def child_config(cls, caller: "ProcessorConfig") -> WebAgentConfig:
        return WebAgentConfig(caller.user_id, caller.policy_channel)

    def run(self, params: DelegateParamsBag) -> ToolResult:
        return self.delegate(
            params.instructions,
            hint="Narrow the query or split it into smaller searches, then retry.",
        )
