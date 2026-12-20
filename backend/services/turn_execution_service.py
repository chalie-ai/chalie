# Copyright 2026 Chalie AI

from __future__ import annotations

import logging
from dataclasses import dataclass
from typing import TYPE_CHECKING, cast

from configs.channels import config_for
from configs.enums.channels import Channel, delegate_type
from models.message_queue import MessageQueue
from models.tool_call import ToolCall
from models.thread import Thread as ThreadRow
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from services.agent_service import AgentService
from services.database import Database
from services.time_utils import utc_now
from services.websocket import Websocket

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from models.agent import Agent
    from services.processor_config import ProcessorConfig

logger = logging.getLogger(__name__)

STOP_REASON_PROCESS_DEATH = "process death"
STOP_REASON_PARENT_STOPPED = "parent stopped"


@dataclass(frozen=True)
class CancelledTurn:
    """A turn stamp_cancelled closed: its execution row, the agent it ended, and
    its own tool calls, whose delegate turns are stopped with it."""

    execution: TurnExecution
    agent: Agent | None
    calls: list[ToolCall]


class TurnExecutionService:
    """CRUD + lifecycle for ``turn_executions``, keyed off ``self.mp``."""

    def __init__(self, mp: "MessageProcessor") -> None:
        self.mp = mp

    def open(self, *, broadcast: bool = True) -> TurnExecution | None:
        if broadcast and self.mp.agent is not None:
            self.mp.announce(AgentService.frame(self.mp.agent))
        try:
            execution = TurnExecution(
                channel=self.mp.channel,
                type=self.mp.config.type_value(),
                turn_id=self.mp.turn_id,
                started_at=utc_now().isoformat(),
                ended_at=None,
                cancel_requested=False,
                state=TurnExecution.WORKING,
                stop_reason=None,
                input_id=self.mp.uid,
            ).save()
        except Exception as exc:
            logger.warning("[TurnExecutionService] open failed for turn_id=%s: %s", self.mp.turn_id, exc)
            return None
        self.mp.execution = execution
        if broadcast:
            self.mp.push_websocket(execution)
        return execution

    def should_stop(self) -> bool:
        execution: TurnExecution | None = self.mp.execution
        if execution is None or execution.id is None:
            return False
        try:
            row = TurnExecution.filter("id", execution.id).first()
        except Exception as exc:
            logger.warning("[TurnExecutionService] should_stop failed for id=%s: %s", execution.id, exc)
            return False
        return bool(row.cancel_requested) if row is not None else False

    def cancel(self) -> TurnExecution | None:
        execution = self.cancel_turn(self.mp.channel, self.mp.turn_id)
        if execution is not None:
            self.mp.execution = execution
        return execution

    @classmethod
    def cancel_turn(cls, channel: str, turn_id: int, stop_reason: str | None = None) -> TurnExecution | None:
        try:
            with Database.transaction():
                cancelled = cls.stamp_cancelled(channel, turn_id, stop_reason)
        except Exception as exc:
            logger.warning(
                "[TurnExecutionService] cancel failed for channel=%s turn_id=%s: %s",
                channel, turn_id, exc,
            )
            return None
        if cancelled is None:
            return None
        cls.propagate_cancel(cancelled)
        return cancelled.execution

    @classmethod
    def cancel_subagents(cls, channel: str, turn_id: int) -> None:
        from abilities.message_subagent import running_subagents  # noqa: PLC0415

        agents = running_subagents(channel, turn_id)
        if not agents:
            return
        stamped: list[CancelledTurn] = []
        with Database.transaction():
            for agent in agents:
                MessageQueue.filter("channel", agent.channel).delete()
                cancelled = cls.stamp_cancelled(agent.channel, agent.turn_id, STOP_REASON_PARENT_STOPPED)
                if cancelled is not None:
                    stamped.append(cancelled)
                else:
                    AgentService.cancel(agent.agent_id)
        for cancelled in stamped:
            cls.propagate_cancel(cancelled)

    @staticmethod
    def stamp_cancelled(channel: str, turn_id: int, stop_reason: str | None) -> CancelledTurn | None:
        execution = TurnExecution.open_turn(channel, turn_id)
        if execution is None:
            return None
        execution.cancel_requested = True
        execution.state = TurnExecution.CANCELLED
        execution.ended_at = utc_now().isoformat()
        execution.stop_reason = stop_reason
        execution.save()
        agent = AgentService.end(
            execution.channel, execution.turn_id, execution.state,
            Transcript.last_id(execution.channel, execution.turn_id),
        )
        calls = ToolCall.by_turn(channel, turn_id)
        MessageQueue.filter_in("tool_call_id", [c.id for c in calls]).filter(
            "channel", Channel.USER.value, "!=",
        ).delete()
        return CancelledTurn(execution=execution, agent=agent, calls=calls)

    @classmethod
    def propagate_cancel(cls, cancelled: CancelledTurn) -> None:
        execution = cancelled.execution
        thread = ThreadRow.of(execution.channel, execution.turn_id)
        if thread is not None:
            config = cls._row_config(execution)
            if delegate_type(execution.channel) is not None:
                Websocket.send_to(thread.user_id, execution, channel=execution.channel)
            elif config is not None and config.BROADCASTS_STATE and config.type_value() is not None:
                Websocket.send_to(thread.user_id, execution)
            if cancelled.agent is not None:
                Websocket.send_to(thread.user_id, AgentService.frame(cancelled.agent))
        children = Transcript.delegate_turns({cast("int", c.id): (c.created_at, None) for c in cancelled.calls})
        for entry in children.values():
            cls.cancel_turn(
                cast("str", entry["channel"]), cast("int", entry["thread_id"]),
                stop_reason=STOP_REASON_PARENT_STOPPED,
            )

    @staticmethod
    def _row_config(execution: TurnExecution) -> ProcessorConfig | None:
        if execution.type is None:
            return None
        try:
            thread = ThreadRow.of(execution.channel, execution.turn_id)
            if thread is None:
                raise ValueError(f"no thread row for channel={execution.channel} turn_id={execution.turn_id}")
            return config_for(execution.type, thread.user_id)
        except ValueError as exc:
            logger.warning(
                "[TurnExecutionService] unknown config type=%r for turn_id=%s — no broadcast: %s",
                execution.type, execution.turn_id, exc,
            )
            return None

    def finish(self, state: str, stop_reason: str | None = None) -> TurnExecution | None:
        current: TurnExecution | None = self.mp.execution
        if current is None or current.id is None:
            self._end_agent_without_row(state)
            return None
        execution = TurnExecution(
            id=current.id,
            channel=current.channel,
            type=current.type,
            turn_id=current.turn_id,
            started_at=current.started_at,
            ended_at=utc_now().isoformat(),
            cancel_requested=current.cancel_requested,
            state=state,
            stop_reason=stop_reason,
            input_id=current.input_id,
        )
        try:
            with self.mp.db.transaction():
                closed = (
                    TurnExecution.filter("id", current.id)
                    .filter("ended_at", None, "IS")
                    .update(ended_at=execution.ended_at, state=state, stop_reason=stop_reason)
                )
                agent = (
                    AgentService.end(execution.channel, execution.turn_id, state, self._response_id(state))
                    if closed else None
                )
        except Exception as exc:
            logger.warning("[TurnExecutionService] finish failed for id=%s: %s", current.id, exc)
            return None
        if closed == 0:
            try:
                row = TurnExecution.get(current.id)
            except Exception as exc:
                logger.warning("[TurnExecutionService] finish re-read failed for id=%s: %s", current.id, exc)
                return None
            if row is not None:
                self.mp.execution = row
            return row
        self.mp.execution = execution
        self.mp.push_websocket(execution)
        if agent is not None:
            self.mp.announce(AgentService.frame(agent))
        return execution

    def _response_id(self, state: str) -> int | None:
        if state == TurnExecution.COMPLETED:
            return self.mp.current_transcript_id
        return Transcript.last_id(self.mp.channel, self.mp.turn_id)

    def _end_agent_without_row(self, state: str) -> None:
        if self.mp.agent is None:
            return
        try:
            with self.mp.db.transaction():
                agent = AgentService.end(self.mp.channel, self.mp.turn_id, state, self._response_id(state))
        except Exception as exc:
            logger.warning(
                "[TurnExecutionService] ending agent #%s failed: %s", self.mp.agent.agent_id, exc,
            )
            return
        if agent is not None:
            self.mp.announce(AgentService.frame(agent))

    @staticmethod
    def sweep_orphaned() -> list[TurnExecution]:
        swept: list[TurnExecution] = []
        agents: list[Agent] = []
        try:
            with Database.transaction():
                for execution in TurnExecution.open_rows():
                    execution.state = TurnExecution.CRASHED
                    execution.stop_reason = STOP_REASON_PROCESS_DEATH
                    execution.ended_at = utc_now().isoformat()
                    execution.save()
                    swept.append(execution)
                agents = AgentService.fail_running()
        except Exception as exc:
            logger.warning("[TurnExecutionService] sweep_orphaned failed: %s", exc)
            return []
        for agent in agents:
            thread = ThreadRow.of(agent.spawned_by_channel, agent.spawned_in_turn)
            if thread is None:
                continue
            Websocket.send_to(thread.user_id, AgentService.frame(agent))
        return swept

    def latest_for_turn(self) -> TurnExecution | None:
        try:
            return (
                TurnExecution.filter("channel", self.mp.channel)
                .filter("turn_id", self.mp.turn_id)
                .order_by("id DESC")
                .limit(1)
                .first()
            )
        except Exception as exc:
            logger.warning(
                "[TurnExecutionService] latest_for_turn failed for channel=%s turn_id=%s: %s",
                self.mp.channel, self.mp.turn_id, exc,
            )
            return None
