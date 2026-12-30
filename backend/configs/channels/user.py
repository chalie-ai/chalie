from __future__ import annotations

from typing import ClassVar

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
- Never fabricate memories you don't have"""
