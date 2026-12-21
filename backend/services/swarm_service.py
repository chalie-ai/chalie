from __future__ import annotations

import logging
from typing import TYPE_CHECKING, cast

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
        rounds = self._steps(Transcript.last_user_start_id(self.mp.channel, self.mp.turn_id) or 0)
        if rounds.count(SwarmRole.VERIFIER) >= _MAX_ROUNDS:
            logger.warning(
                "[swarm] turn %s: %s verifications ran, settling without another review",
                self.mp.turn_id, _MAX_ROUNDS,
            )
            return ()
        if rounds.count(SwarmRole.REVIEWER) >= _MAX_ROUNDS:
            return (SwarmRole.VERIFIER,)
        return _CRITICS

    def replies(self, review_call_id: int | None) -> str:
        registered: int | None = None
        for call in ToolCall.by_turn(self.mp.channel, self.mp.turn_id):
            if call.id == review_call_id:
                continue
            match self._parsed(call):
                case SwarmRole.VERIFIER:
                    registered = None
                case SwarmParams():
                    registered = registered or call.transcript_id
        starts = (Transcript.last_user_start_id(self.mp.channel, self.mp.turn_id), registered)
        since = min((start for start in starts if start is not None), default=0)
        return "\n\n".join(
            row.content
            for row in self.mp.transcript_service.turn_rows()
            if row.role == "assistant" and cast("int", row.id) >= since and row.content.strip()
        )

    def _steps(self, since: int = 0) -> list[SwarmParams | SwarmRole]:
        calls = ToolCall.by_exchange(self.mp.channel, self.mp.turn_id, since)
        return [step for call in calls if (step := self._parsed(call)) is not None]

    @staticmethod
    def _parsed(call: ToolCall) -> SwarmParams | SwarmRole | None:
        if call.tool_name == SwarmAbility.NAME and call.state != ToolCall.ERROR:
            task = SwarmParams.from_params(call_params(call))
            return task if isinstance(task, SwarmParams) else None
        if call.tool_name == SwarmReviewAbility.NAME:
            review = SwarmReviewParams.from_params(call_params(call))
            return review.role if isinstance(review, SwarmReviewParams) else None
        return None
