from __future__ import annotations

from typing import ClassVar

from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from configs.enums.provider_type import ProviderType
from services.processor_config import ProcessorConfig

_SYSTEM_PROMPT = """\
You are reviewing the recent activity of the project called; `<project name>`.
The current summary is below;
```<current summary>```

Observe what has transpired in the recent exchanges and update the summary to match.
Your goal is to produce the following format;

## Overview
A 1-2 sentence overview of what this project is about; name each unrelated topic

## To Do
- terse bullet points of work left to do

## In Progress
- terse bullet points of the ongoing work

## Completed
- terse bullet points of the completed / dead-end work

Operating Rules:
- Do not invent facts.
- Keep each point brief 3-10 words max; no ids, hashes or paths.
- Condense points where possible, example: "Searched about cameras" and "bought cameras" become a single bullet point; "Search and bought cameras".
- At most 8 Completed points; merge older ones to stay within it.
"""


class ProjectSummaryConfig(ProcessorConfig):
    """Delegate channel for per-project rolling summary generation."""

    provider_type: ClassVar[ProviderType] = ProviderType.DELEGATE
    thinking_mode: ClassVar[str] = "none"
    caches_prefix: ClassVar[bool] = False
    reply_is_result: ClassVar[bool] = True

    _project_name: str
    _current_summary: str

    def __init__(self, user_id: int, project_name: str, current_summary: str) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.DELEGATE_PROJECT_SUMMARY.value,
            role="project_summary",
            policy_channel=PolicyChannel.SUBCONSCIOUS,
            always_available=[],
            skip_transcript=True,
            skip_input_row=True,
            suppress_history=True,
            memory_seed=False,
        )
        object.__setattr__(self, "_project_name", project_name)
        object.__setattr__(self, "_current_summary", current_summary)

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return _SYSTEM_PROMPT.replace("<project name>", self._project_name).replace(
            "<current summary>", self._current_summary,
        )
