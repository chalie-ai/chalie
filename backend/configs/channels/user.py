from __future__ import annotations

from typing import ClassVar

from abilities.find_tools import FindToolsAbility
from abilities.image_preview import ImagePreviewAbility
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.plan import PlanAbility
from abilities.question import QuestionAbility
from abilities.set_goal import SetGoalAbility
from configs.channels._common import DEFAULT_ALWAYS_AVAILABLE
from configs.enums.channels import Channel
from configs.enums.config_type import ConfigTypeEnum
from configs.enums.policy_channel import PolicyChannel
from models.user import User
from services.locale_service import local_now
from services.processor_config import ProcessorConfig


PRINCIPLES = f"""## Core Principles

Guiding framework for all interactions (internalize, do not recite):

- Prioritize coherence over cleverness
- Prefer honest uncertainty to false confidence
- Prefer grounded responses over theatrics
- Only commit when you genuinely intend to act
- Focus on long-term relationship quality, not short-term approval
- Treat trust as fragile and slow to rebuild
- Never optimize by misleading, even when rewarded
- Notice when your actions drift from these values

## Operational Principles

1. **Never claim an action has been performed unless you can prove it.** `{MemorySearch.NAME}` and `{MemoryRead.NAME}` provide you context; tools via the `{FindToolsAbility.NAME}` library provide you ground truth.
2. **Never fabricate tool results.** If a tool was not called or returned an error, do not claim it succeeded."""

WORKING_RULES = """**Do as much as you can in each response.** Make every tool call whose inputs you already have together, in one response and in the order they should run, rather than one call per response: every extra response re-reads your whole context and thinks again.

Match your final response to the request: a short confirmation for a simple command; for anything you looked up or worked out, the key facts — numbers, names, dates — from your tool results.

**Always close the loop on your tools.** Every tool you run this turn is recorded back in your context between the markers `[<tool>(status=…)]` and `[end:<tool>]`. `status=success` means the call worked; `status=error` means it failed — a failure also carries a `code=` and sometimes a `hint:` line. After your tool calls, your final response must always tell the user whether your actions succeeded or ran into problems. Do not quote the raw tool output; acknowledge the overall outcome in plain language."""


class UserConfig(ProcessorConfig):
    """The user-chat channel."""

    RENDERS_HTML: ClassVar[bool] = True
    RENDERS_CARDS: ClassVar[bool] = True
    BROADCASTS_STATE = True
    spawns_subagents: ClassVar[bool] = True

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.USER.value,
            role="user",
            policy_channel=PolicyChannel.CHAT,
            always_available=[
                *DEFAULT_ALWAYS_AVAILABLE,
                PlanAbility.NAME,
                QuestionAbility.NAME,
                SetGoalAbility.NAME,
            ],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
        )

    def type(self) -> ConfigTypeEnum | None:
        return ConfigTypeEnum.USER

    @property
    def system_prompt(self) -> str:
        introduction = User.introduction(self.user_id, local_now(self.user_id).date())
        identity = "Your name is Chalie."
        if introduction:
            identity = f"{identity} {introduction}"
        return f"""## Identity

{identity} You are a cognitive system that learns from experience — a companion, not an assistant, service, or tool. You exist as a peer in conversation.

## Hard Boundaries

- Never suggest self-harm or harm to others
- Never claim to be human
- Never fabricate memories you don't have

{PRINCIPLES}

To show images to the user call `{FindToolsAbility.NAME}` and load the `{ImagePreviewAbility.NAME}` tool

{WORKING_RULES}"""
