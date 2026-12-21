from __future__ import annotations

import logging
from typing import TYPE_CHECKING

from abilities._delegate import call_params
from abilities.swarm import SwarmAbility
from abilities.swarm_review import SwarmReviewAbility
from configs.enums.swarm_role import SwarmRole
from contracts.params.swarm_params_bag import SwarmParams
from contracts.params.swarm_review_params_bag import SwarmReviewParams
from models.tool_call import ToolCall
from models.transcript import Transcript

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_MAX_ROUNDS = 3
_CRITICS = (SwarmRole.REVIEWER, SwarmRole.RESULT_CRITIC, SwarmRole.METHOD_CRITIC)


class SwarmService:
    """Reads a thread's stored tool calls to name the registered task and the reviews it still owes."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp

    def task(self) -> SwarmParams | None:
        return next((step for step in reversed(self._steps()) if isinstance(step, SwarmParams)), None)

    def due_roles(self) -> tuple[SwarmRole, ...]:
        if not self.mp.swarms:
            return ()
        steps = self._steps()
        if not any(isinstance(step, SwarmParams) for step in steps):
            return ()
        match steps[-1]:
            case SwarmRole.VERIFIER:
                return ()
            case SwarmRole():
                return (SwarmRole.VERIFIER,)
        if steps.count(SwarmRole.VERIFIER) >= _MAX_ROUNDS:
            logger.warning(
                "[swarm] turn %s: %s verifications ran, settling without another review",
                self.mp.turn_id, _MAX_ROUNDS,
            )
            return ()
        if steps.count(SwarmRole.REVIEWER) >= _MAX_ROUNDS:
            return (SwarmRole.VERIFIER,)
        return _CRITICS

    def _steps(self) -> list[SwarmParams | SwarmRole]:
        since = Transcript.last_user_start_id(self.mp.channel, self.mp.turn_id) or 0
        calls = ToolCall.by_exchange(self.mp.channel, self.mp.turn_id, since)
        return [step for call in calls if (step := self._parsed(call)) is not None]

    @staticmethod
    def _parsed(call: ToolCall) -> SwarmParams | SwarmRole | None:
        if call.tool_name == SwarmAbility.NAME:
            task = SwarmParams.from_params(call_params(call))
            return task if isinstance(task, SwarmParams) else None
        if call.tool_name == SwarmReviewAbility.NAME:
            review = SwarmReviewParams.from_params(call_params(call))
            return review.role if isinstance(review, SwarmReviewParams) else None
        return None
