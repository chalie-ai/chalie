# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from datetime import timedelta
from typing import ClassVar

from configs.enums.channels import delegate_agent_id
from configs.enums.plan_task_status import PlanTaskStatus
from models.agent import Agent
from models.plan_task import PlanTask
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from models.ws_message import WsMessage
from services.time_utils import parse_utc, utc_now


CRASHED_TEXT = "This session has crashed, start a new one"
CANCELLED_TEXT = "This session has been cancelled, start a new one"
ARCHIVE_AFTER = timedelta(days=7)
LIST_WITHIN = timedelta(hours=24)


class AgentService:
    """Ends agents with their turns, and projects their rows for a caller."""

    _STATUS: ClassVar[dict[str, str]] = {
        TurnExecution.COMPLETED: Agent.DONE,
        TurnExecution.CANCELLED: Agent.CANCELLED,
        TurnExecution.CRASHED: Agent.FAILED,
    }

    _CLOSED: ClassVar[frozenset[str]] = frozenset({PlanTaskStatus.DONE.value, PlanTaskStatus.CANCELLED.value})

    @classmethod
    def end(cls, channel: str, turn_id: int, state: str, response_id: int | None = None) -> Agent | None:
        agent = cls.on_turn(channel, turn_id)
        if agent is None:
            return None
        status = cls._STATUS[state]
        if not Agent.end(agent.agent_id, turn_id, status, response_id):
            return None
        return Agent.by_id(agent.agent_id)

    @classmethod
    def on_turn(cls, channel: str, turn_id: int) -> Agent | None:
        agent = cls.of_channel(channel)
        return agent if agent is not None and agent.turn_id == turn_id else None

    @staticmethod
    def of_channel(channel: str) -> Agent | None:
        agent_id = delegate_agent_id(channel)
        agent = Agent.by_id(agent_id) if agent_id is not None else None
        return agent if agent is not None and agent.channel == channel else None

    @staticmethod
    def fail_running() -> list[Agent]:
        ended = (
            Agent.by_id(a.agent_id)
            for a in Agent.running()
            if Agent.end(a.agent_id, a.turn_id, Agent.FAILED, Transcript.last_id(a.channel, a.turn_id))
        )
        return [a for a in ended if a is not None]

    @staticmethod
    def cancel(agent_id: int) -> Agent | None:
        return Agent.by_id(agent_id) if Agent.cancel(agent_id) else None

    @staticmethod
    def last_output(agent: Agent) -> str | None:
        if agent.status == Agent.FAILED:
            return CRASHED_TEXT
        if agent.status == Agent.CANCELLED:
            return CANCELLED_TEXT
        if agent.response_id is None:
            return None
        row = Transcript.get(agent.response_id)
        if row is None:
            raise RuntimeError(f"subagent #{agent.agent_id}'s response row {agent.response_id} does not exist")
        return row.content

    @staticmethod
    def archived(agent: Agent, after: timedelta = ARCHIVE_AFTER) -> bool:
        if agent.status == Agent.RUNNING:
            return False
        row = Transcript.get(agent.response_id)
        return row is None or parse_utc(row.created_at) < utc_now() - after

    @staticmethod
    def spawn_call_id(agent: Agent) -> int | None:
        first = Transcript.filter("channel", agent.channel).order_by("id ASC").first()
        if first is None or first.tool_call_id is None:
            return None
        return int(first.tool_call_id)

    @classmethod
    def summary(cls, agent: Agent) -> str:
        call_id = cls.spawn_call_id(agent)
        call = ToolCall.filter("id", call_id).first() if call_id is not None else None
        return call.summary if call is not None else ""

    @classmethod
    def plan_progress(cls, agent: Agent) -> dict[str, int] | None:
        starts, _ = Transcript.turn_starts(agent.channel, agent.turn_id, 1, None)
        if not starts:
            return None
        tasks = PlanTask.for_transcript(starts[0])
        if not tasks:
            return None
        return {
            "done": sum(1 for task in tasks if task.status in cls._CLOSED),
            "total": len(tasks),
        }

    @classmethod
    def view(cls, agent: Agent) -> dict[str, object]:
        row = agent.to_dict()
        row["thread_id"] = row.pop("turn_id")
        row["spawned_in_thread"] = row.pop("spawned_in_turn")
        return {
            **row, "channel": agent.channel, "summary": cls.summary(agent),
            "plan": cls.plan_progress(agent),
        }

    @classmethod
    def frame(cls, agent: Agent) -> WsMessage:
        return WsMessage(type="agent_changed", agent=cls.view(agent))
