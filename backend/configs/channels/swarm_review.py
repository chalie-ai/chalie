from __future__ import annotations

from typing import TYPE_CHECKING

from abilities.artifact_search import ArtifactSearchAbility
from abilities.bash import BashAbility
from abilities.read import ReadAbility
from abilities.search import SearchAbility
from abilities.search_files import SearchFilesAbility
from abilities.vision import VisionAbility
from abilities.web_fetch import WebFetchAbility
from configs.enums.channels import Channel
from configs.enums.swarm_role import SwarmRole
from services.processor_config import ProcessorConfig

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel

_BRIEF = (
    "You get a task, its definition of done, the agent's handover and its latest reply. "
    "Check the work yourself with your tools; do not take the agent's word for it. "
    "Answer with a concise report."
)

_SYSTEM_PROMPTS: dict[SwarmRole, str] = {
    SwarmRole.REVIEWER: (
        f"You are a reviewer. {_BRIEF} Do your own discovery and leave no stone unturned. "
        "Report what is correct, what is not correct and what is incomplete."
    ),
    SwarmRole.RESULT_CRITIC: f"You are a critic of the result. {_BRIEF} Is the result valid?",
    SwarmRole.METHOD_CRITIC: (
        f"You are a critic of the method. {_BRIEF} Are the methodology and the implementation sound?"
    ),
    SwarmRole.VERIFIER: (
        f"You are a verifier. {_BRIEF} Prove the result works: run the code, check research claims "
        "at their source, look at the images. Compare what you find with the definition of done."
    ),
}


class SwarmReviewConfig(ProcessorConfig):
    """Processor config for one review agent of a swarm turn."""

    BROADCASTS_STATE = False
    RENDERS_HTML = False
    CAN_ASK = False

    _review_role: SwarmRole

    def __init__(self, user_id: int, policy_channel: "PolicyChannel", role: SwarmRole) -> None:
        tools = [
            ReadAbility.NAME,
            SearchFilesAbility.NAME,
            VisionAbility.NAME,
            ArtifactSearchAbility.NAME,
            WebFetchAbility.NAME,
            SearchAbility.NAME,
        ]
        if role is SwarmRole.VERIFIER:
            tools.append(BashAbility.NAME)
        super().__init__(
            user_id=user_id,
            channel=Channel.DELEGATE_SWARM_REVIEW.value,
            role="swarm_review",
            policy_channel=policy_channel,
            always_available=tools,
            memory_seed=False,
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=True,
            max_steps=40,
        )
        object.__setattr__(self, "_review_role", role)

    @property
    def system_prompt(self) -> str:
        """Invoked by PromptService._system_prompt_body for this channel."""
        return _SYSTEM_PROMPTS[self._review_role]
