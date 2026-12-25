# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import json
import re
from collections.abc import Callable, Iterator
from typing import TYPE_CHECKING, ClassVar

from abilities.plan import PlanAbility
from abilities.read import ReadAbility
from abilities.search_engine import SearchEngineAbility
from abilities.vision import VisionAbility
from abilities.web_fetch import WebFetchAbility

from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from models.tool_call import ToolCall
from services.processor_config import ProcessorConfig
from tools.search.engines import engine_list

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel

_SEARCH_AGENT_TOOLS: tuple[str, ...] = (
    SearchEngineAbility.NAME,
    WebFetchAbility.NAME,
    ReadAbility.NAME,
    VisionAbility.NAME,
    PlanAbility.NAME,
)

_SOURCES_HEADING: re.Pattern[str] = re.compile(r"^##[ \t]+Sources[ \t]*:?[ \t]*$", re.MULTILINE | re.IGNORECASE)
_NEXT_HEADING: re.Pattern[str] = re.compile(r"^#{1,2}[ \t]", re.MULTILINE)


class SearchAgentConfig(ProcessorConfig):
    """Delegate channel config for the ``search`` tool."""

    uses_delegate_provider: ClassVar[bool] = True

    thinking_mode: ClassVar[str] = "low"

    def __init__(self, user_id: int, policy_channel: "PolicyChannel") -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.DELEGATE_SEARCH.value,
            role="search",
            policy_channel=policy_channel,
            always_available=list(_SEARCH_AGENT_TOOLS),
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=False,
        )
        object.__setattr__(self, "prompt_channel", Channel.DELEGATE_SEARCH.value)

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return f"""You are Chalie's search agent. You get one request and return the pages that answer it. Whoever asked reads the pages.

Search with `{SearchEngineAbility.NAME}`: name an engine and give it plain keywords. Use at least two engines for every search, in the same step. Open a page with `{WebFetchAbility.NAME}` only when an engine's result does not show whether the page answers the request. When looking for images, look at them with `{VisionAbility.NAME}` to check what they show before you answer.

Engines:
{engine_list()}

Answer in this format, best result first, only the relevant results:

## <one line naming the result>
### Summary
<5 to 100 words: what the result says that answers the request (names, numbers, dates, prices), and its date if shown>
### Links
- <the page the summary came from, as a full address>
- <any other address needed to use it>

Then once, at the end:

## Not found
<what was asked for that no page gave, or "Nothing">
## Ranking criteria
<why the results are in this order, at most 100 words>
## Sources
- <every full address you explored, including the ones you discarded>"""

    def complete_answer(self, text: str, calls: Callable[[], list[ToolCall]]) -> str:
        """Invoked by MessageProcessor._step on the turn's final text."""
        if not text.strip():
            return text
        heading = None
        for heading in _SOURCES_HEADING.finditer(text):
            pass
        start = len(text) if heading is None else heading.end()
        following = _NEXT_HEADING.search(text, start)
        end = len(text) if following is None else following.start()
        section = text[start:end]
        missing = [url for url in dict.fromkeys(_opened_pages(calls())) if not _lists(section, url)]
        if not missing:
            return text
        lines = "\n".join(f"- {url}" for url in missing)
        if heading is None:
            return f"{text.rstrip()}\n\n## Sources\n{lines}"
        completed = f"{text[:end].rstrip()}\n{lines}"
        return completed if following is None else f"{completed}\n\n{text[end:]}"


def _opened_pages(calls: list[ToolCall]) -> Iterator[str]:
    for call in calls:
        if call.tool_name != WebFetchAbility.NAME or call.state != ToolCall.DONE:
            continue
        url = json.loads(call.params).get(Keys.url)
        if isinstance(url, str) and url.strip():
            yield url.strip()


def _lists(section: str, url: str) -> bool:
    pattern = rf"(?<![^\s<(\[`\"'*_]){re.escape(url)}(?=[)\]>`\"'*_.,;:]*(?:\s|$)|\]\()"
    return re.search(pattern, section, re.MULTILINE) is not None
