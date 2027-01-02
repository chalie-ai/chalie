from __future__ import annotations

import logging
from collections.abc import Callable
from typing import cast

from models.agent import Agent
from models.compaction import Compaction
from models.message_queue import MessageQueue
from models.scheduled_item import ScheduledItem
from models.thread import Thread
from models.transcript import Transcript
from models.tool_call import ToolCall
from models.turn_execution import TurnExecution
from services.database import Database
from services.scheduler_service import delete_scheduled_item

logger = logging.getLogger(__name__)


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
            Transcript.retire_turn_id(channel, turn_id)
            if channel == ScheduledItem.SCHEDULE_CHANNEL:
                delete_scheduled_item(turn_id, user_id)
        logger.info("[THREAD DELETE] channel=%s turn=%d removed lanes=%d", channel, turn_id, len(lanes))
        return thread_row_ids

    @staticmethod
    def _lanes(channel: str, turn_id: int) -> set[tuple[str, int]]:
        lanes: set[tuple[str, int]] = set()
        level = {(channel, turn_id)}
        while level:
            lanes |= level
            level = {child for lane in level for child in ThreadDeleteService._children(*lane)} - lanes
        return lanes

    @staticmethod
    def _children(channel: str, turn_id: int) -> list[tuple[str, int]]:
        rows = Transcript.filter("channel", channel).filter("turn_id", turn_id)
        children = Transcript.delegate_turns({
            cast("int", call.id): (call.created_at, call.ended_at)
            for call in ToolCall.filter_in("transcript_id", rows.pluck("id")).get()
        })
        return [
            (cast("str", child["channel"]), cast("int", child["thread_id"])) for child in children.values()
        ]

    @staticmethod
    def _purge(channel: str, turn_id: int) -> list[int]:
        rows = Transcript.filter("channel", channel).filter("turn_id", turn_id)
        transcript_ids = cast("list[int]", rows.pluck("id"))
        ToolCall.filter_in("transcript_id", transcript_ids).delete()
        Compaction.filter("channel", channel).filter_in("opening_id", transcript_ids).delete()
        rows.delete()
        Agent.filter("spawned_by_channel", channel).filter("spawned_in_turn", turn_id).delete()
        MessageQueue.filter("channel", channel).filter("thread_id", turn_id).delete()
        TurnExecution.filter("channel", channel).filter("turn_id", turn_id).delete()
        threads = Thread.filter("channel", channel).filter("turn_id", turn_id)
        thread_row_ids = cast("list[int]", threads.pluck("id"))
        threads.delete()
        return thread_row_ids
