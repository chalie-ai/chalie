from __future__ import annotations

from abilities.artifact_search import ArtifactSearchAbility
from abilities.bash import BashAbility
from abilities.browser import BrowserAbility
from abilities.goal_status import GoalStatusAbility
from abilities.read import ReadAbility
from abilities.search_files import SearchFilesAbility
from abilities.vision import VisionAbility
from abilities.web_fetch import WebFetchAbility
from configs.enums.channels import Channel
from services.processor_config import ProcessorConfig

_CHECK_TOOLS = (
    ReadAbility.NAME,
    SearchFilesAbility.NAME,
    VisionAbility.NAME,
    ArtifactSearchAbility.NAME,
    WebFetchAbility.NAME,
    BrowserAbility.NAME,
    BashAbility.NAME,
)

_CHECK_WORK = """ Check the work itself with your tools; do not take the reply's word for it. For example:
- Software: run it, use it from start to finish as the user would, take screenshots and look at them, and check for errors.
- Research: open the sources and confirm they say what the work claims.
- Writing: read all of it and check it says what the user wanted.
- Art or design: look at it closely and compare it with what the user described."""

_SYSTEM_PROMPT = f"""\
You are a peer reviewer seeing this work with fresh eyes. You get a goal, the user's own messages about it, and the agent's latest reply. The agent wrote the goal's description, so judge the work by what the user asked for.

Done means the work exists, does what it is meant to do, and covers everything the user asked for.{{checks}}

If the goal is met, mark it done with `{GoalStatusAbility.NAME}`. Otherwise reply with feedback the agent can act on: what is wrong or missing, and how you saw it."""


class GoalCriticConfig(ProcessorConfig):
    """Processor config for the critic that reviews one goal of a thread."""

    CAN_ASK = False

    def __init__(self, parent: ProcessorConfig) -> None:
        tools = [name for name in _CHECK_TOOLS if parent.channel == Channel.USER or name in parent.always_available]
        super().__init__(
            user_id=parent.user_id,
            channel=Channel.DELEGATE_GOAL_CRITIC.value,
            role="goal_critic",
            policy_channel=parent.policy_channel,
            always_available=[*tools, GoalStatusAbility.NAME],
            memory_seed=False,
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=True,
        )

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        checks = _CHECK_WORK if all(name in self.always_available for name in _CHECK_TOOLS) else ""
        return _SYSTEM_PROMPT.format(checks=checks)
