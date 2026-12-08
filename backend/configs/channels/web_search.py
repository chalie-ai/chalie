# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from abilities.bash import BashAbility
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.news import NewsAbility
from abilities.plan import PlanAbility
from abilities.read import ReadAbility
from abilities.search import SearchAbility
from abilities.web_fetch import WebFetchAbility

from configs.enums.channels import Channel
from services.processor_config import ProcessorConfig

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel

_WEB_SEARCH_TOOLS: tuple[str, ...] = (
    SearchAbility.NAME,
    NewsAbility.NAME,
    WebFetchAbility.NAME,
    ReadAbility.NAME,
    BashAbility.NAME,
)


class WebSearchConfig(ProcessorConfig):
    """Delegate channel config for the ``web_search`` tool."""

    RENDERS_HTML: ClassVar[bool] = True
    uses_delegate_provider: ClassVar[bool] = True

    thinking_mode: ClassVar[str] = "low"

    def __init__(self, policy_channel: "PolicyChannel") -> None:
        tools = list(_WEB_SEARCH_TOOLS)
        super().__init__(
            channel=Channel.DELEGATE_WEB_SEARCH.value,
            role="web_search",
            policy_channel=policy_channel,
            always_available=[*tools, MemorySearch.NAME, MemoryRead.NAME, PlanAbility.NAME],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
        )
        object.__setattr__(self, "prompt_channel", Channel.DELEGATE_WEB_SEARCH.value)

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return """You are a focused web-research agent. You receive one research query and answer it from the web.

Be efficient. Run ONE search, then work from the result snippets — they usually already answer the query. Read a full page only when the snippets are genuinely insufficient for a specific missing detail, and read at most the one or two most relevant pages. Do not re-search to fill gaps; synthesise from what the first search and any targeted reads gave you.

Cite the sources you actually used. Never fabricate URLs, quotes, or facts. If the web yields nothing useful, say so plainly.

Return a concise synthesis that directly answers the query."""
