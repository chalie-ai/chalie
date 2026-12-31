# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from abilities.calendar import CalendarAbility
from abilities.contacts import ContactsAbility
from abilities.email import EmailAbility
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch

from configs.channels._common import SUBAGENT_ALWAYS_AVAILABLE
from configs.enums.channels import Channel
from configs.enums.provider_type import ProviderType
from services.processor_config import ProcessorConfig

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel


class PimAgentConfig(ProcessorConfig):
    """Delegate channel config for the ``pim_agent`` tool."""

    RENDERS_HTML: ClassVar[bool] = True
    provider_type: ClassVar[ProviderType] = ProviderType.DELEGATE

    thinking_mode: ClassVar[str] = "low"

    def __init__(self, user_id: int, policy_channel: "PolicyChannel") -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.DELEGATE_PIM_AGENT.value,
            role="pim_agent",
            policy_channel=policy_channel,
            always_available=[
                EmailAbility.NAME, CalendarAbility.NAME, ContactsAbility.NAME,
                *SUBAGENT_ALWAYS_AVAILABLE,
            ],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
        )
        object.__setattr__(self, "prompt_channel", Channel.DELEGATE_PIM_AGENT.value)

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return (
            "You are Chalie's Personal Information Manager. Execute the user's "
            "instruction using your tools: "
            f"{EmailAbility.NAME}, {CalendarAbility.NAME}, {ContactsAbility.NAME}, {MemorySearch.NAME}, "
            f"{MemoryRead.NAME}. Calendar "
            "and email are always fetched live (never from a cache). Your final answer "
            "MUST list each tool you called and its result, and be terse. Explicitly "
            "state what succeeded and what failed — never blur a partial failure into a "
            "success. If a calendar, contacts, or email action fails because no mail "
            "provider is connected, tell the user exactly, verbatim: \"You currently do "
            "not have a connected calendar thus I can't perform this action. You need to "
            "connect a mail provider.\""
        )
