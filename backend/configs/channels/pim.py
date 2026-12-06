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
from abilities.plan import PlanAbility

from configs.enums.channels import Channel
from services.processor_config import ProcessorConfig

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel


class PimConfig(ProcessorConfig):
    """Delegate channel config for the ``pim`` tool."""

    RENDERS_HTML: ClassVar[bool] = True
    uses_delegate_provider: ClassVar[bool] = True

    thinking_mode: ClassVar[str] = "low"

    def __init__(self, policy_channel: "PolicyChannel") -> None:
        super().__init__(
            channel=Channel.DELEGATE_PIM.value,
            role="pim",
            policy_channel=policy_channel,
            always_available=[
                EmailAbility.NAME, CalendarAbility.NAME, ContactsAbility.NAME,
                MemorySearch.NAME, MemoryRead.NAME, PlanAbility.NAME,
            ],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
        )
        object.__setattr__(self, "prompt_channel", Channel.DELEGATE_PIM.value)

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