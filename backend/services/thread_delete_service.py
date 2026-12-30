from __future__ import annotations

import logging
from collections.abc import Callable
from typing import TypeVar, cast

from abilities.goal_critic import GoalCriticAbility
from models.agent import Agent
from models.compaction import Compaction
from models.message_queue import MessageQueue
from models.model import Model
from models.query import Query
from models.scheduled_item import ScheduledItem
from models.thread import Thread
from models.transcript import Transcript
from models.tool_call import ToolCall
from models.turn_execution import TurnExecution
from services.database import Database
from services.scheduler_service import delete_scheduled_item

logger = logging.getLogger(__name__)

T = TypeVar("T", bound=Model)


class ThreadDeleteService:
    """Hard-removes a thread and everything that exists only for it."""

    @staticmethod
    def remove(
        channel: str, turn_id: int, user_id: int, guard: Callable[[str, int], None]
    ) -> list[int]:
        thread_row_ids: list[int] = []
        with Database.transaction():
            guard(channel, turn_id)
            lanes = ThreadDeleteService._lanes(channel, turn_id)
            for lane_channel, lane_turn in lanes:
                thread_row_ids.extend(ThreadDeleteService._purge(lane_channel, lane_turn))
                if lane_turn is not None:
                    Transcript.retire_turn_id(lane_channel, lane_turn)
            if channel == ScheduledItem.SCHEDULE_CHANNEL:
                delete_scheduled_item(turn_id, user_id)
        logger.info("[THREAD DELETE] channel=%s turn=%d removed lanes=%d", channel, turn_id, len(lanes))
        return thread_row_ids

    @staticmethod
    def _lanes(channel: str, turn_id: int) -> list[tuple[str, int | None]]:
        lanes: list[tuple[str, int | None]] = [(channel, turn_id)]
        seen = {channel}
        index = 0
        while index < len(lanes):
            lane_channel, lane_turn = lanes[index]
            index += 1
            spawns = (
                Agent.spawned_by(lane_channel) if lane_turn is None
                else Agent.spawned_on(lane_channel, lane_turn)
            )
            for agent in spawns:
                if agent.channel not in seen:
                    seen.add(agent.channel)
                    lanes.append((agent.channel, None))
        reviews = {
            cast("int", call.id): (call.created_at, call.ended_at)
            for call in ToolCall.by_turn(channel, turn_id)
            if call.tool_name == GoalCriticAbility.NAME
        }
        for entry in Transcript.delegate_turns(reviews).values():
            lanes.append((cast("str", entry["channel"]), cast("int", entry["thread_id"])))
        return lanes

    @staticmethod
    def _purge(channel: str, turn_id: int | None) -> list[int]:
        rows = ThreadDeleteService._lane(Transcript.filter("channel", channel), "turn_id", turn_id)
        transcript_ids = cast("list[int]", rows.pluck("id"))
        ToolCall.filter_in("transcript_id", transcript_ids).delete()
        compactions = Compaction.filter("channel", channel)
        if turn_id is not None:
            compactions = compactions.filter_in("opening_id", transcript_ids)
        compactions.delete()
        rows.delete()
        ThreadDeleteService._lane(Agent.filter("spawned_by_channel", channel), "spawned_in_turn", turn_id).delete()
        ThreadDeleteService._lane(MessageQueue.filter("channel", channel), "thread_id", turn_id).delete()
        ThreadDeleteService._lane(TurnExecution.filter("channel", channel), "turn_id", turn_id).delete()
        threads = ThreadDeleteService._lane(Thread.filter("channel", channel), "turn_id", turn_id)
        thread_row_ids = cast("list[int]", threads.pluck("id"))
        threads.delete()
        return thread_row_ids

    @staticmethod
    def _lane(query: Query[T], column: str, turn_id: int | None) -> Query[T]:
        return query if turn_id is None else query.filter(column, turn_id)
