from __future__ import annotations

import logging
import string
import threading

from abilities.goal_status import GoalStatusAbility
from abilities.message_thread import MessageThreadAbility
from configs.channels.goal_critic import GoalCriticConfig
from configs.enums.config_type import ConfigTypeEnum
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from models.goal import Goal
from models.thread import Thread
from services.background_turn import BackgroundThread

_LOG = "[GOAL CRITIC]"

_SOURCE = "goal_critic"

_MET = (
    "The goal labelled `{name}` with id `{goal_id}` looks complete. "
    f"If you agree, use the `{GoalStatusAbility.NAME}` tool and mark the goal done"
)

_NOT_MET = (
    "The goal labelled `{name}` with id `{goal_id}` did not pass critic review. "
    "The critic said; {reply}. If you agree, perform the critic fixes, "
    f"else use the `{GoalStatusAbility.NAME}` tool and mark the goal done"
)

_PASS = "pass"

_LOCK = threading.Lock()
_REVIEWING: set[int] = set()

logger = logging.getLogger(__name__)


class GoalCriticService:
    """Reviews a thread's open goals after a settled chat turn and messages the verdicts back."""

    def review(self, thread_id: int, reply: str) -> None:
        thread = Thread.get(thread_id)
        if thread is None:
            return
        with _LOCK:
            if thread_id in _REVIEWING:
                return
            _REVIEWING.add(thread_id)
        try:
            for goal in Goal.open_for_thread(thread_id):
                self._review_goal(thread, goal, reply)
        finally:
            with _LOCK:
                _REVIEWING.discard(thread_id)

    def _review_goal(self, thread: Thread, goal: Goal, reply: str) -> None:
        config = GoalCriticConfig(thread.user_id)
        background = BackgroundThread(lambda: config, _LOG, _SOURCE)
        mp = background.run(
            _critic_prompt(goal, reply),
            metadata={"origin": {"type": ConfigTypeEnum.USER.value, "thread_id": thread.turn_id}},
        )
        label = f"goal {goal.goal_id} critic"
        if not background.completed(mp, label):
            logger.warning("%s skipping goal %s — its critic turn did not settle", _LOG, goal.goal_id)
            return
        current = Goal.in_thread(goal.thread_id, goal.goal_id)
        if current is None or current.status in (
            PlanTaskStatus.DONE.value,
            PlanTaskStatus.CANCELLED.value,
        ):
            return
        verdict = mp.result()
        met = verdict.strip(string.punctuation + string.whitespace).lower() == _PASS
        if met:
            message = _MET.format(name=goal.name, goal_id=goal.goal_id)
        else:
            message = _NOT_MET.format(name=goal.name, goal_id=goal.goal_id, reply=verdict)
        mp.dispatch_service.dispatch(
            MessageThreadAbility.NAME,
            {Keys.thread_id.value: thread.turn_id, Keys.message.value: message},
        )


def _critic_prompt(goal: Goal, reply: str) -> str:
    return (
        f"Goal: {goal.name}\n"
        f"Description: {goal.description}\n\n"
        f"The agent's latest reply:\n{reply}"
    )