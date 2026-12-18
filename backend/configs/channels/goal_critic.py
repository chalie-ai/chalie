from __future__ import annotations

from abilities.find_tools import FindToolsAbility
from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig

_SYSTEM_PROMPT = """\
You are a critic. You get a goal the user set and the agent's latest reply. Check the work yourself with your tools; do not take the reply's word for it. If the goal is met, answer only PASS. Otherwise answer briefly with what is still missing."""


class GoalCriticConfig(ProcessorConfig):
    """Processor config for the post-turn critic that reviews a thread's open goals."""

    BROADCASTS_STATE = False
    RENDERS_HTML = False

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.GOAL_CRITIC.value,
            role="goal_critic",
            policy_channel=PolicyChannel.CHAT,
            always_available=[FindToolsAbility.NAME],
            memory_seed=False,
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=True,
            max_steps=40,
        )

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return _SYSTEM_PROMPT