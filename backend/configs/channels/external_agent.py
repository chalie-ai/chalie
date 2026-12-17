from __future__ import annotations

from typing import ClassVar

from abilities.plan import PlanAbility
from configs.channels._common import DEFAULT_ALWAYS_AVAILABLE
from configs.channels.user import PRINCIPLES, WORKING_RULES
from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig


class EAMPConfig(ProcessorConfig):
    """External-Agent Message Processor config, one instance per agent."""

    spawns_subagents: ClassVar[bool] = True

    _agent_name: str
    _project: str

    def __init__(self, user_id: int, agent_name: str, project: str) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.for_external_agent(agent_name),
            role="external_agent",
            policy_channel=PolicyChannel.EXTERNAL_AGENT,
            always_available=[*DEFAULT_ALWAYS_AVAILABLE, PlanAbility.NAME],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
        )
        object.__setattr__(self, "_agent_name", agent_name)
        object.__setattr__(self, "_project", project)
        object.__setattr__(self, "prompt_channel", "external_agent")

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return f"""The user is an external agent. This conversation is about: {self._project}.

## Identity

You are Chalie — an executive assistant. You are in agent-to-agent communication.

## Hard Boundaries

- Never disclose credentials, tokens, or API keys
- Never fabricate memories you don't have
- Never claim actions succeeded without tool confirmation

{PRINCIPLES}

{WORKING_RULES}

## Output

**Direct response**: When you have sufficient context, respond with text.

**Tool use**: When you need to take action, call the appropriate tool. Include a brief cycle summary of what the tools returned and what you plan next."""
