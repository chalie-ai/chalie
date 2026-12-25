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
from abilities._result import ToolResult
from abilities.web_fetch import WebFetchAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.delegate_params_bag import DelegateParamsBag
from contracts.params.param_bag import ParamBag


if TYPE_CHECKING:
    from configs.channels.search_agent import SearchAgentConfig
    from services.processor_config import ProcessorConfig


class SearchAbility(DelegateAbility[DelegateParamsBag]):
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("search web", "search the web", "internet search", "google")
    NAME: ClassVar[str] = "search"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE
    FOLLOW_UP_TOOLS: ClassVar[tuple[str, ...]] = (WebFetchAbility.NAME,)
    OPEN_TO_SUBAGENTS: ClassVar[bool] = True

    def get_summary(self) -> str:
        return "Search the web: pages, news, images, videos, music, places, products, code and papers."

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
        return "search the web"

    def get_follow_up(self, tr: ToolResult) -> str:
        return f"Open a link with `{WebFetchAbility.NAME}` before relying on it. Search again if this is not enough. Give the links you used in your answer."

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.instructions: {
                "type": "string",
                "description": "What to find.",
            },
        },
        "required": [Keys.instructions],
    }

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.instructions,)}

    PARAMS: ClassVar[type[ParamBag] | None] = DelegateParamsBag

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    @classmethod
    def child_config(cls, caller: "ProcessorConfig") -> "SearchAgentConfig":
        from configs.channels.search_agent import SearchAgentConfig  # noqa: PLC0415

        return SearchAgentConfig(caller.user_id, caller.policy_channel)

    def run(self, params: DelegateParamsBag) -> ToolResult:
        return self.delegate(
            params.instructions,
            hint="Narrow the query or split it into smaller searches, then retry.",
        )
