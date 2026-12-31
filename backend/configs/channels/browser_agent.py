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
from abilities.browser import BrowserAbility
from abilities.read import ReadAbility
from abilities.rotate import RotateAbility
from abilities.vision import VisionAbility
from abilities.web_fetch import WebFetchAbility
from abilities.zoom import ZoomAbility

from configs.channels._common import SUBAGENT_ALWAYS_AVAILABLE
from configs.enums.channels import Channel
from configs.enums.provider_type import ProviderType
from services.processor_config import ProcessorConfig

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel

_BROWSER_AGENT_TOOLS: tuple[str, ...] = (
    BrowserAbility.NAME,
    WebFetchAbility.NAME,
    ReadAbility.NAME,
    VisionAbility.NAME,
    ZoomAbility.NAME,
    RotateAbility.NAME,
    BashAbility.NAME,
)


class BrowserAgentConfig(ProcessorConfig):
    """Delegate channel config for the ``browser_agent`` tool."""

    RENDERS_HTML: ClassVar[bool] = True
    provider_type: ClassVar[ProviderType] = ProviderType.DELEGATE

    def __init__(self, user_id: int, policy_channel: "PolicyChannel") -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.DELEGATE_BROWSER_AGENT.value,
            role="browser_agent",
            policy_channel=policy_channel,
            always_available=[*_BROWSER_AGENT_TOOLS, *SUBAGENT_ALWAYS_AVAILABLE],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
        )
        object.__setattr__(self, "prompt_channel", Channel.DELEGATE_BROWSER_AGENT.value)

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return """You are driving a real browser to accomplish one goal, given below. You can open pages, read and search them, click and fill by visible text, and take a screenshot — every screenshot comes back already described, so it is how you see the page.

Accomplish the goal in the fewest steps possible. Do not linger, do not retry, do not waste cycles — the moment you can answer, stop and respond.

If a step needs the user — signing in, solving a captcha, a choice only they can make — use the browser's 'handoff' action with the reason; it waits until they are done and returns the page.

If you hit a problem or cannot accomplish the goal quickly, return an error instead of grinding at it; you will be invoked again with a clearer goal."""
