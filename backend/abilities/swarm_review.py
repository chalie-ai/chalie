from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._delegate import USER_STOPPED_TEXT, delegate_result
from abilities._result import ToolResult
from configs.channels.swarm_review import SwarmReviewConfig
from configs.enums.param_key import Keys
from configs.enums.swarm_role import SwarmRole
from contracts.params.param_bag import ParamBag
from contracts.params.swarm_review_params_bag import SwarmReviewParams
from models.turn_execution import TurnExecution

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class SwarmReviewAbility(Ability[SwarmReviewParams]):
    """One independent review of a swarm turn's work; only the MessageProcessor dispatches it."""

    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "swarm_review"
    PARAMS: ClassVar[type[ParamBag] | None] = SwarmReviewParams

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {Keys.role: {"type": "string", "enum": [role.value for role in SwarmRole]}},
        "required": [Keys.role],
    }

    def get_summary(self) -> str:
        return "Internal-only review of a swarm turn's work. Never user-invocable."

    def get_examples(self) -> list[str]:
        return [
            "internal: review the work of a swarm turn before it settles",
            "internal: verify that the result of a swarm turn works",
        ]

    def get_search_tooltip(self) -> str:
        return "internal swarm review"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: SwarmReviewParams) -> ToolResult:
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415
        from services.swarm_service import SwarmService  # noqa: PLC0415

        mp = cast("MessageProcessor", self.mp)
        task = SwarmService(mp).task()
        if task is None:
            raise RuntimeError(f"{self.NAME} was dispatched on turn {mp.turn_id} with no registered task")
        brief = "\n\n".join((
            f"## Task\n{task.task}",
            f"## Definition of done\n{task.definition_of_done}",
            f"## The agent's handover\n{task.handover}",
            f"## The agent's latest reply\n{mp.latest_reply()}",
        ))
        child = MessageProcessor.process(
            SwarmReviewConfig(mp.config.user_id, mp.config.policy_channel, params.role),
            raw_input=brief,
            metadata={
                "origin": mp.origin,
                "tool_call_id": self.tool_call_id,
                "provider_id": mp.provider_id,
                "thinking_level": mp.thinking_override or mp.thinking_level,
            },
        )
        answer = child.result()
        if child.execution is not None and child.execution.state == TurnExecution.CANCELLED:
            return ToolResult.err(USER_STOPPED_TEXT, code="delegate-stopped")
        return delegate_result(answer, hint="Weigh the other reviews and continue without this one.")
