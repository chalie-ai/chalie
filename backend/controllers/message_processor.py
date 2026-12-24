# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import base64
import json
import logging
import re
import time
import uuid
from collections import Counter
from collections.abc import Callable, Iterator, Sequence
from concurrent.futures import Future
from contextlib import contextmanager
from dataclasses import dataclass, field
from functools import partial
from threading import Thread, get_ident
from typing import TYPE_CHECKING, Literal, cast, overload

from abilities._delegate import agent_config, replies_late, reply_follow_on, reply_to_caller, replying_tools
from abilities.thread_compaction import ThreadCompaction
from abilities.turn_compaction import TurnCompaction
from abilities.message_parent import MessageParentAbility, ended_on_message_parent, holds
from abilities.message_subagent import awaits_reply
from abilities.plan import PlanAbility, plans
from abilities._result import ToolResult, download
from abilities._vision_impl import vision_failed
from abilities.read import ReadAbility
from abilities.vision import VisionAbility
from configs.channels import config_for
from configs.enums.channels import Channel, delegate_type
from configs.enums.config_type import ConfigTypeEnum
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from configs.enums.provider_type import ProviderType
from configs.enums.thinking_level import ThinkingLevel
from exceptions import (
    CompactionFailed,
    ContextLimit,
    EmptyCompletionLoop,
    ProviderResponseError,
    ProviderRetriesExhaustedError,
    ProviderTimeoutError,
    RunAwayLoop,
    StepCapExceeded,
    ThreadArchived,
    VaultLockedError,
    VideoNotAccepted,
)
from models.agent import Agent
from models.plan_task import PLAN_NUDGE, PlanTask
from models.provider_request import ProviderRequest
from models.message_queue import MessageQueue
from models.project import Project
from models.tool_call import ToolCall
from models.thread import Thread as ThreadRow
from models.turn_execution import TurnExecution
from models.turn_signal import TurnSignal
from models.transcript import Transcript
from models.transcript_thinking import TranscriptThinking
from services.agent_service import AgentService
from services.compaction_service import CompactionService
from services.database import Database
from services.dispatch_service import DispatchService
from services.gist_service import GistService
from services.message_queue_service import MessageQueueService
from services.prompt_service import PromptService
from services.provider_cache_service import ProviderCacheService
from services.provider_service import ProviderService
from services.tool_call_service import ToolCallService
from services.transcript_service import TranscriptService
from services.turn_compaction_service import TurnCompactionService
from services.turn_execution_service import TurnExecutionService
from services.websocket import Websocket
from tools.browser.session import close_session

if TYPE_CHECKING:
    from contracts.json_serializable import JsonSerializable
    from models.provider_response import ProviderResponse
    from services.processor_config import ProcessorConfig

logger = logging.getLogger(__name__)

_PROVIDER_RETRY_WAITS_S: tuple[float, ...] = (
    1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0,
)

_RETRY_STOP_POLL_S = 1.0

_RUNAWAY_TEXT_LIMIT = 3

_EMPTY_COMPLETION_STEER_LIMIT = 2
_EMPTY_COMPLETION_STEER = (
    "Your previous reply was empty — no message and no tool calls. An empty "
    "reply is never a valid answer. Address the user's request now: call the "
    "tools you need, or write your reply."
)

_CLOSED_TASK = (PlanTaskStatus.DONE, PlanTaskStatus.CANCELLED)

_CONTEXT_LIMIT_RECOVERY_LIMIT = 3

_STEP_COMPACTION_AT = 0.9

_GROWTH_MARGIN_STEPS = 2

_PREEMPTIVE_COMPACTION_AT = 0.85

_TOTAL_LINES = re.compile(r"total_lines=(\d+)")
_ECHOED_CALL = re.compile(r"^\[(\w+)\] \{")

_IN_CONTEXT = {"image": "Image in context — {label}", "video": "Video in context — {label}"}

_DROPPED = {
    "image": "Image dropped (over this model's limit of {limit} images per request) — {label}",
    "video": "Video dropped (over this model's limit of {limit} videos per request) — {label}",
}


def _kind(payload: dict[str, str]) -> str:
    return "video" if str(payload.get("mime_type", "")).startswith("video/") else "image"


def _mark_dropped(content: str, entries: list[tuple[str, str]], limit: int) -> str:
    lines = content.split("\n")
    for kind, label in entries:
        line = _IN_CONTEXT[kind].format(label=label)
        if not label or line not in lines:
            continue
        lines[lines.index(line)] = _DROPPED[kind].format(label=label, limit=limit)
    return "\n".join(lines)


def _without_echoed_calls(text: str, tool_calls: list[dict[str, object]]) -> str:
    names = {call["name"] for call in tool_calls}
    lines = (text or "").splitlines()
    kept = [line for line in lines if not ((match := _ECHOED_CALL.match(line.strip())) and match[1] in names)]
    return text if len(kept) == len(lines) else "\n".join(kept).strip()


def _queued_config(channel: str, user_id: int) -> ProcessorConfig:
    agent = AgentService.of_channel(channel)
    if agent is not None:
        return agent_config(agent, user_id)
    for config_type in ConfigTypeEnum:
        try:
            config = config_for(config_type, user_id)
        except ValueError:
            continue
        if config.channel == channel:
            return config
    raise ValueError(f"no config opens the turn of a message queued on {channel}")


def _working(channel: str, agent: Agent | None) -> bool:
    return TurnExecution.open_on(channel) is not None or (agent is not None and agent.status == Agent.RUNNING)


def _lane_busy(channel: str, thread_id: int, type_: str | None, agent: Agent | None, role: str) -> bool:
    if agent is not None:
        return _working(channel, agent)
    if type_ is None:
        return TurnExecution.open_for_role(channel, role) is not None
    return TurnExecution.lane_open(channel, type_, thread_id) is not None


@dataclass
class _Waiter:
    """A caller blocked on a queued message: the config its turn runs on, and
    the future the turn that opens it completes."""

    config: ProcessorConfig
    future: Future[MessageProcessor] = field(default_factory=Future)


_waiters: dict[int, _Waiter] = {}


class _TurnCancelled(Exception):
    """Raised internally when a cancel request is observed mid-turn; caught by
    ``_drive`` to stamp the execution CANCELLED (never leaves this module)."""


class MessageProcessor:
    """Drives one LLM turn (§1.1). Constructed inert; run via :meth:`process`."""

    turn_compacted_call_id: int | None = None

    def __init__(
        self,
        config: ProcessorConfig,
        turn_id: int = -1,
        raw_input: str = "",
        metadata: dict[str, object] | None = None,
    ) -> None:
        self.config = config
        self.raw_input = raw_input
        self.metadata: dict[str, object] = metadata if metadata is not None else {}
        self.channel: str = config.channel
        self.turn_id: int = turn_id
        self._forked: bool = turn_id != -1

        self.uid: int | None = None
        self.current_transcript_id: int | None = None
        self.execution: TurnExecution | None = None
        self.agent: Agent | None = None
        self.active_tools: list[str] = []
        self.thinking_level: str = "low"
        self.thinking_override: str | None = None
        self.provider_id: int | None = None
        self.turn_compacted_call_id = None
        self.seeding_turn_zero: bool = False
        self._placed_attachments: list[str] = []
        self._trigger_channel: str | None = cast("str | None", self.metadata.get("trigger_channel"))
        self._trigger_turn_id: int | None = cast("int | None", self.metadata.get("trigger_turn_id"))
        self._thread: Thread | None = None
        self._result_text: str = ""
        self.crash_exception: Exception | None = None

        self._text_emissions: Counter[str] = Counter()
        self._model_steps: int = 0

        self._empty_completions: int = 0
        self._re_asks: int = 0
        self._system: str = ""
        self._conversation: list[dict[str, object]] = []
        self._pending_images: list[tuple[str, dict[str, str]]] = []
        self._media_calls: dict[str, int] = {}
        self._answered_through = 0
        self._turn_image_limit: int | None = None
        self._turn_video_limit: int | None = None
        self._follow_ons: list[tuple[str, dict[str, object]]] = []
        self._idle_since_nudge: bool = False
        self._interrupted_answer: tuple[str, int | None] | None = None
        self._context_limit_hits: int = 0
        self._context_occupied: int | None = None
        self._replaced_tool_results: set[str] = set()
        self.last_response: "ProviderResponse | None" = None
        self.compaction_tokens_saved: int | None = None

        self._consumed_through: int = 0
        self.consumed_joins: dict[int, list[Transcript]] = {}
        self.memory_pointers: str = ""
        self.skill_pointers: str = ""
        self._held: tuple[int, list[Callable[[], None]]] | None = None

        self.db = Database()

        self.transcript_service = TranscriptService(self)
        self.tool_call_service = ToolCallService(self)
        self.turn_execution_service = TurnExecutionService(self)
        self.provider_service = ProviderService(self)
        self.compaction_service = CompactionService(self)
        self.dispatch_service = DispatchService(self)
        self.prompt_service = PromptService(self)
        self.gist_service = GistService(self)


    def push_websocket(self, instance: "JsonSerializable | None") -> None:
        self._send(partial(self.broadcast_as, instance, self.channel))

    def announce(self, instance: "JsonSerializable") -> None:
        self._send(partial(Websocket.send_to, self.config.user_id, instance))

    def _send(self, emit: "Callable[[], None]") -> None:
        held = self._held
        if held is not None and held[0] == get_ident():
            held[1].append(emit)
            return
        emit()

    def broadcast_as(self, instance: "JsonSerializable | None", channel: str) -> None:
        if delegate_type(channel) is not None:
            Websocket.send_to(self.config.user_id, instance, channel=channel)
        elif self.config.BROADCASTS_STATE and self.config.type_value() is not None:
            Websocket.send_to(self.config.user_id, instance)

    @contextmanager
    def _atomic(self) -> Iterator[None]:
        sends: list[Callable[[], None]] = []
        self._held = (get_ident(), sends)
        try:
            with self.db.transaction():
                yield
        finally:
            self._held = None
        for emit in sends:
            emit()


    @property
    def fork_view(self) -> bool:
        return self._forked or self.channel in (Channel.USER, Channel.SCHEDULE)

    @property
    def history_turn_id(self) -> int:
        return self.turn_id if self._trigger_turn_id is None else self._trigger_turn_id

    @property
    def origin(self) -> dict[str, object] | None:
        inherited = self.metadata.get("origin")
        if inherited is not None:
            return cast("dict[str, object]", inherited)
        if self.config.BROADCASTS_STATE and self.turn_id != -1:
            return {"type": self.config.type_value(), "thread_id": self.turn_id}
        return None

    @classmethod
    def process(
        cls,
        config: ProcessorConfig,
        raw_input: str = "",
        metadata: dict[str, object] | None = None,
        turn_id: int = -1,
    ) -> MessageProcessor:
        mp = cls(config, turn_id=turn_id, raw_input=raw_input, metadata=metadata)
        mp.begin()
        return mp

    @overload
    @classmethod
    def deliver(
        cls,
        config: ProcessorConfig,
        text: str,
        *,
        role: str,
        thread_id: int = 0,
        files: list[str] | None = None,
        tool_call_id: int | None = None,
        origin: dict[str, object] | None = None,
        response_id: int | None = None,
        project_id: int | None = None,
        wait: Literal[True],
        thinking_level: str | None = None,
    ) -> MessageProcessor: ...

    @overload
    @classmethod
    def deliver(
        cls,
        config: ProcessorConfig,
        text: str,
        *,
        role: str,
        thread_id: int = 0,
        files: list[str] | None = None,
        tool_call_id: int | None = None,
        origin: dict[str, object] | None = None,
        response_id: int | None = None,
        project_id: int | None = None,
        wait: Literal[False] = False,
        thinking_level: str | None = None,
    ) -> MessageProcessor | None: ...

    @classmethod
    def deliver(
        cls,
        config: ProcessorConfig,
        text: str,
        *,
        role: str,
        thread_id: int = 0,
        files: list[str] | None = None,
        tool_call_id: int | None = None,
        origin: dict[str, object] | None = None,
        response_id: int | None = None,
        project_id: int | None = None,
        wait: bool = False,
        thinking_level: str | None = None,
    ) -> MessageProcessor | None:
        from services.vault_service import get_vault_service

        mp = cls(
            config, turn_id=thread_id if thread_id > 0 else -1, raw_input=text,
            metadata={
                "tool_call_id": tool_call_id, "origin": origin, "response_id": response_id,
                "thinking_level": thinking_level,
            },
        )
        waiter: _Waiter | None = None
        queued = idle = False
        with mp._atomic():
            sealed = not get_vault_service().is_unlocked()
            agent = AgentService.of_channel(mp.channel)
            if thread_id > 0:
                thread = ThreadRow.of(mp.channel, thread_id)
                if thread is not None and thread.archived:
                    raise ThreadArchived(mp.channel, thread_id)
            busy = _lane_busy(mp.channel, thread_id, config.type_value(), agent, role)
            if busy or sealed or MessageQueue.oldest(mp.channel, thread_id) is not None:
                queued, idle = True, not busy
                if MessageQueueService.enqueue(
                    mp.channel, role, thread_id, text, user_id=config.user_id, files=files,
                    tool_call_id=tool_call_id, origin=origin, response_id=response_id,
                ):
                    mp.push_websocket(TurnSignal.message_queue(mp, thread_id))
                if wait:
                    row = MessageQueue.waiting(mp.channel, role, thread_id)
                    assert row is not None
                    waiter = _waiters.setdefault(cast("int", row.id), _Waiter(config))
            else:
                mp._open_turn()
                if project_id is not None and not ThreadRow.set_project(mp.channel, mp.turn_id, project_id):
                    raise RuntimeError(f"{mp.channel}/{mp.turn_id}: no thread to file under project {project_id}")
                mp._link_files(files or [])
                mp._resume(agent)
                mp.turn_execution_service.open()
        if queued:
            if idle:
                cls._drain_lane(mp.channel, thread_id)
            return waiter.future.result() if waiter is not None else None
        mp._start()
        return mp

    @classmethod
    def drain(cls, channel: str) -> MessageProcessor | None:
        mp: MessageProcessor | None = None
        for lane in MessageQueue.lanes(channel):
            opened = cls._drain_lane(channel, lane)
            if opened is not None:
                mp = opened
        return mp

    @classmethod
    def _drain_lane(cls, channel: str, lane: int) -> MessageProcessor | None:
        from services.vault_service import get_vault_service

        if not get_vault_service().is_unlocked():
            return None
        peeked: MessageQueue | None = None
        try:
            peeked = MessageQueue.oldest(channel, lane)
            if peeked is None:
                return None
            waiter = _waiters.get(cast("int", peeked.id))
            config = waiter.config if waiter is not None else _queued_config(channel, peeked.user_id)
            mp = cls(config, turn_id=lane if lane > 0 else -1)
            with mp._atomic():
                agent = AgentService.of_channel(channel)
                if agent is not None and agent.status in (Agent.CANCELLED, Agent.FAILED):
                    MessageQueue.filter("channel", channel).delete()
                    return None
                if lane > 0 and (thread := ThreadRow.of(channel, lane)) is not None and thread.archived:
                    MessageQueue.filter("channel", channel).filter("thread_id", lane).delete()
                    dropped = _waiters.pop(cast("int", peeked.id), None)
                    if dropped is not None:
                        dropped.future.set_exception(ThreadArchived(channel, lane))
                    return None
                queued = MessageQueue.oldest(channel, lane)
                if queued is None or queued.id != peeked.id:
                    return None
                if _lane_busy(channel, lane, mp.config.type_value(), agent, queued.role):
                    return None
                queued.delete()
                mp.push_websocket(TurnSignal.message_queue(mp, lane))
                mp.raw_input = queued.message
                mp.metadata["tool_call_id"] = queued.tool_call_id
                mp.metadata["origin"] = None if queued.origin is None else json.loads(queued.origin)
                mp.metadata["response_id"] = queued.response_id
                mp._open_turn()
                mp._link_files(cast("list[str]", json.loads(queued.files)) if queued.files else [])
                mp._resume(agent)
                mp.turn_execution_service.open()
        except Exception as exc:  # noqa: BLE001 — the message waits; log, never raise
            logger.exception("[MessageProcessor] %s: opening the turn of its oldest queued message failed", channel)
            failed = _waiters.pop(cast("int", peeked.id), None) if peeked is not None else None
            if failed is not None:
                failed.future.set_exception(exc)
            return None
        mp._start()
        waiter = _waiters.pop(cast("int", peeked.id), None)
        if waiter is not None:
            waiter.future.set_result(mp)
        return mp

    @classmethod
    def compact_idle(cls, channel: str, turn_id: int, user_id: int) -> bool:
        mp = cls(_queued_config(channel, user_id), turn_id=turn_id)
        with mp._atomic():
            agent = AgentService.of_channel(channel)
            if _lane_busy(channel, turn_id, mp.config.type_value(), agent, mp.config.role) or (
                MessageQueue.oldest(channel, turn_id) is not None
            ):
                return False
            hold = mp.turn_execution_service.open(broadcast=False)
            if hold is None:
                return False
        try:
            before = ThreadRow.of(channel, turn_id)
            mp._read_thread_settings()
            mp._compact_thread()
            if before is not None and before.context_size is not None:
                ThreadRow.clear_context_size(channel, turn_id, before.context_size)
        finally:
            try:
                hold.delete()
            finally:
                mp.push_websocket(TurnSignal.updated(mp))
                cls._drain_lane(channel, turn_id)
        return True

    def begin(self) -> None:
        from services.vault_service import get_vault_service

        if not get_vault_service().is_unlocked():
            raise VaultLockedError(
                "Vault is locked — a turn may not open while the vault is sealed"
            )
        with self.db.transaction():
            self._open_turn()
        self.turn_execution_service.open()
        self._start()

    def _open_turn(self) -> None:
        agent = self.metadata.get("agent")
        if isinstance(agent, Agent):
            agent.turn_id = 1
            self.agent = agent.insert()
            self.config = self.config.on_channel(self.agent.channel)
            self.channel = self.config.channel
        self.turn_id = self.transcript_service.allocate_turn()
        if self.agent is not None and self.turn_id != self.agent.turn_id:
            raise RuntimeError(
                f"subagent {self.agent.agent_id}: its own channel {self.channel} "
                f"already holds turns; its first opened as turn {self.turn_id}"
            )
        if self.config.external_turn_id:
            self._forked = self.transcript_service.turn_exists()
        elif self._forked and not self.transcript_service.turn_exists():
            raise ValueError("Invalid turn_id specified")
        self.uid = self._open_input_row()
        level = self.metadata.get("thinking_level")
        if isinstance(level, str):
            provider_id = cast("int | None", self.metadata.get("provider_id"))
            if provider_id is None:
                thread = ThreadRow.of(self.channel, self.turn_id)
                if thread is not None:
                    provider_id = thread.provider_id
            ThreadRow.set_settings(self.channel, self.turn_id, provider_id, level)
        self.current_transcript_id = self.uid
        if self.uid is not None:
            self._consumed_through = self.uid

    def _resume(self, agent: Agent | None) -> None:
        if agent is None:
            return
        if not Agent.resume(agent.agent_id):
            current = Agent.by_id(agent.agent_id)
            status = current.status if current is not None else "gone"
            raise RuntimeError(f"subagent #{agent.agent_id} is {status}: no turn of its can open")
        self.agent = Agent.by_id(agent.agent_id)

    def _start(self) -> None:
        self.metadata["turn_id"] = self.turn_id
        self._thread = Thread(target=self._drive, daemon=True, name=f"turn-{self.turn_id}")
        self._thread.start()

    def _open_input_row(self) -> int | None:
        if self.config.skip_input_row:
            return None
        return self.transcript_service.append_input(
            self.raw_input,
            tool_call_id=cast("int | None", self.metadata.get("tool_call_id")),
        )

    def _link_files(self, files: list[str]) -> None:
        import os

        from models.transcript_file import TranscriptFile
        from services.file_mapper_service import FileMapperService

        for rel in files:
            self._placed_attachments.append(os.path.join(FileMapperService.get_documents_path(), rel))
            if self.uid is not None:
                TranscriptFile(transcript_id=self.uid, path=rel).link()

    def result(self) -> str:
        if self._thread is not None:
            self._thread.join()
        return self._result_text


    def _drive(self) -> None:
        answer = ""
        try:
            if self.config.role == "user":
                self._maybe_fire_gist()
            self._setup()
            response = self._step()
            while not self._settle(response):
                response = self._step()
        except _TurnCancelled:
            self.turn_execution_service.finish(TurnExecution.CANCELLED)
        except Exception as exc:  # noqa: BLE001 — the drive thread is the last line of defence
            logger.exception("[MessageProcessor] turn %s crashed", self.turn_id)
            self.crash_exception = exc
            self.turn_execution_service.finish(TurnExecution.CRASHED, str(exc))
        else:
            answer = response.text or ""
            self._post_turn()
        self._close_browser_tab()
        self._report_to_caller(answer)
        self.drain(self.channel)

    def _step(self) -> "ProviderResponse":
        response = self._send_fitting()
        if self.agent is not None and response.model and response.model != self.agent.model:
            self.agent.record_model(response.model)
            self.announce(AgentService.frame(self.agent))
        self.last_response = response
        self._record_context_size(response)
        tool_calls = response.tool_calls
        if not tool_calls:
            if not (response.text or "").strip() and not self._model_steps:
                self._capture_thinking_trace(response)
                self._empty_completions += 1
                if self._empty_completions > _EMPTY_COMPLETION_STEER_LIMIT:
                    raise EmptyCompletionLoop(
                        f"turn {self.turn_id}: model returned "
                        f"{self._empty_completions} empty completions (no text, "
                        f"no tool calls) — refusing to settle an unanswered turn",
                    )
                logger.warning(
                    "[MessageProcessor] turn %s: empty completion %s/%s — steering a retry",
                    self.turn_id, self._empty_completions, _EMPTY_COMPLETION_STEER_LIMIT,
                )
                trace = response.thinking_block
                self._append(
                    f"[thinking]{trace}[end_thinking]\n\n{_EMPTY_COMPLETION_STEER}"
                    if trace and trace.strip() else _EMPTY_COMPLETION_STEER
                )
                return self._step()
            re_ask = self.config.re_ask(response.text or "")
            if re_ask and self._re_asks < self.config.re_ask_limit:
                self._re_asks += 1
                logger.warning(
                    "[MessageProcessor] turn %s: unusable reply %s/%s — asking again",
                    self.turn_id, self._re_asks, self.config.re_ask_limit,
                )
                self._append_reply(response, response.text or "")
                self._append(re_ask)
                return self._step()
            self._append_reply(response, response.text or "")
            return response
        response.text = _without_echoed_calls(response.text, tool_calls)
        self._model_steps += 1
        max_steps = self.config.max_steps
        if max_steps is not None and self._model_steps > max_steps:
            raise StepCapExceeded(f"turn {self.turn_id} exceeded max_steps={max_steps}")
        self._guard_runaway(response.text)
        self._store(response.text, settled=False)
        self._capture_thinking_trace(response)
        self._append_reply(response, response.text)
        self._dispatch_tools(tool_calls)
        if self._closes_plan(response.text, tool_calls):
            return response
        if any(call["name"] != PlanAbility.NAME for call in tool_calls):
            self._idle_since_nudge = False
        self._track_growth(response)
        return self._step()

    def _closes_plan(self, text: str, tool_calls: list[dict[str, object]]) -> bool:
        if not (text or "").strip() or self.uid is None:
            return False
        if any(
            call["name"] != PlanAbility.NAME
            or cast("dict[str, object]", call["input"]).get(Keys.action) not in ("update", "advance")
            for call in tool_calls
        ):
            return False
        tasks = PlanTask.for_transcript(self.uid)
        return bool(tasks) and all(task.status in _CLOSED_TASK for task in tasks)

    def _owes_nudge(self) -> bool:
        if not plans(self.config) or self._idle_since_nudge or self.uid is None:
            return False
        if all(task.status in _CLOSED_TASK for task in PlanTask.for_transcript(self.uid)):
            return False
        if awaits_reply(self.channel, self.turn_id):
            return False
        return not ended_on_message_parent(self.channel, self.turn_id, self.uid)

    def _blocks_waiting(self) -> bool:
        lane = self.turn_id if self.config.type_value() is not None else 0
        return MessageQueue.oldest(self.channel, lane) is not None

    def _record_context_size(self, response: "ProviderResponse") -> None:
        if self.config.suppress_history:
            return
        occupied = response.context_tokens
        if occupied is None:
            return
        window = self.provider_service.context_limit(self.provider_type())
        if not window:
            return
        context_size = min(1.0, occupied / window)
        if not ThreadRow.set_context_size(self.channel, self.turn_id, context_size):
            logger.warning(
                "[MessageProcessor] turn %s: no thread row on channel %s — context "
                "size %s stored nowhere", self.turn_id, self.channel,
                round(context_size, 4),
            )
        self.push_websocket(TurnSignal.context_size(self, context_size))

    def _track_growth(self, response: "ProviderResponse") -> None:
        occupied = response.context_tokens
        if occupied is None:
            return
        window = self.provider_service.context_limit(self.provider_type())
        if not window:
            return
        previous = self._context_occupied
        self._context_occupied = occupied
        compact_at = round(_STEP_COMPACTION_AT * window)
        if occupied >= compact_at:
            logger.info(
                "[MessageProcessor] turn %s: context at %s of the %s-token window (%s%%), at or "
                "over the %s%% compaction point — compacting before the next step",
                self.turn_id, occupied, window, round(occupied * 100 / window),
                round(_STEP_COMPACTION_AT * 100),
            )
            self._context_occupied = None
            self._recover_context(ContextLimit(
                f"Context at {occupied} of the {window}-token window, at or over "
                f"{_STEP_COMPACTION_AT:.0%} of it",
                self, window=window, measured=occupied,
            ))
            return
        if previous is None:
            return
        growth = occupied - previous
        room = window - occupied
        if growth <= 0 or room > _GROWTH_MARGIN_STEPS * growth:
            return
        logger.info(
            "[MessageProcessor] turn %s: context at %s of the %s-token window (%s%%) and "
            "growing %s a step — compacting before the next step",
            self.turn_id, occupied, window, round(occupied * 100 / window), growth,
        )
        self._context_occupied = None
        self._recover_context(ContextLimit(
            f"Context at {occupied} of the {window}-token window, growing {growth} tokens a step",
            self, window=window, measured=occupied,
        ))

    def _swap_oversized_tool_result(self) -> bool:
        last_assistant = -1
        for i, message in enumerate(self._conversation):
            if message.get("role") == "assistant":
                last_assistant = i
        candidates = [
            i for i, message in enumerate(self._conversation)
            if i > last_assistant
            and message.get("role") == "tool"
            and str(message.get("tool_call_id")) not in self._replaced_tool_results
        ]
        if not candidates:
            return False
        index = max(candidates, key=lambda i: len(str(self._conversation[i].get("content") or "")))
        message = self._conversation[index]
        name = str(message.get("name") or "")
        content = str(message.get("content") or "")
        call_id = str(message.get("tool_call_id"))
        if name == ReadAbility.NAME:
            found = _TOTAL_LINES.search(content)
            body = (
                "The selected text is too large to fit in the context window. "
                f"The file has {found.group(1)} lines. Read a smaller range with "
                f"{Keys.start_line} and {Keys.end_line}."
                if found else
                "The selected text is too large to fit in the context window. Read a "
                f"smaller range with {Keys.start_line} and {Keys.end_line}."
            )
        else:
            path = download(content, name)
            body = (
                "The tool result was too large to fit in the context window. The full "
                f"output is saved at {path}. Use the read tool with "
                f"{Keys.start_line}/{Keys.end_line}, or the bash tool (e.g. grep, head, "
                f"sed -n), to read the parts you need."
            )
        rendered = self.dispatch_service._render(name, ToolResult.err(body, code="too-large"))
        self.tool_call_service.mark_oversized(content, rendered)
        message["content"] = rendered
        self._replaced_tool_results.add(call_id)
        logger.warning(
            "[ContextOverflow] turn %s: replaced the largest fresh tool result (%s, %s chars) "
            "with an error render and re-sending the step",
            self.turn_id, name, len(content),
        )
        return True

    def _carries_new_file(self) -> bool:
        return any(message.get("images") for message in self._conversation[self._answered_through:])

    def _fail_fresh_looks(self, cause: Exception) -> bool:
        videos_only = isinstance(cause, VideoNotAccepted)
        failed: list[str] = []
        doomed: list[dict[str, object]] = []
        for message in self._conversation:
            images = message.get("images")
            if not isinstance(images, list) or not images:
                continue
            labels = self._labels(message, images)
            fresh_list = [
                index for index, label in enumerate(labels)
                if label in self._media_calls
                and (not videos_only or _kind(cast("dict[str, str]", images[index])) == "video")
            ]
            if not fresh_list:
                continue
            fresh = set(fresh_list)
            failed.extend(labels[index] for index in fresh_list)
            drop = {
                _IN_CONTEXT[_kind(cast("dict[str, str]", images[index]))].format(label=labels[index])
                for index in fresh_list
            }
            content = message.get("content")
            if isinstance(content, str):
                message["content"] = "\n".join(
                    line for line in content.split("\n") if line not in drop
                )
            kept = [index for index in range(len(images)) if index not in fresh]
            if kept:
                message["images"] = [images[index] for index in kept]
                message["image_labels"] = [labels[index] for index in kept]
            else:
                del message["images"]
                message.pop("image_labels", None)
            remaining = message.get("content")
            if not message.get("images") and isinstance(remaining, str) and not remaining.strip():
                doomed.append(message)
        if not failed:
            return False
        self._conversation = [
            message for message in self._conversation if not any(message is gone for gone in doomed)
        ]
        rendered = self.dispatch_service._render(VisionAbility.NAME, vision_failed(cause))
        for label in failed:
            original = self.tool_call_service.fail(self._media_calls.pop(label), rendered)
            for message in self._conversation:
                content = message.get("content")
                if isinstance(content, str) and original in content:
                    message["content"] = content.replace(original, rendered)
        logger.warning(
            "[MessageProcessor] turn %s: the request carrying %s freshly attached file(s) failed (%s) — failing their vision calls and re-sending the step",
            self.turn_id, len(failed), cause,
        )
        return True

    def _recover_context(self, limit: ContextLimit) -> None:
        if TurnCompactionService.foldable_calls(self):
            logger.warning(
                "[ContextLimit] %s tokens against a %s window — turn compaction of turn %s on %s",
                limit.measured or "?", limit.window or "?", self.turn_id, self.channel,
            )
            rendered = self.dispatch_service.dispatch(
                TurnCompaction.NAME, {"act_summary": "Compacting this turn"},
            )
            if rendered.startswith(f"[{TurnCompaction.NAME}(status=error"):
                raise CompactionFailed(
                    f"turn compaction failed on turn {self.turn_id} channel={self.channel}: "
                    f"{rendered.strip()}"
                )
            if self._conversation:
                self._conversation = [
                    self._conversation[0],
                    {"role": "assistant", "content": "", "tool_calls": [
                        {"id": TurnCompaction.NAME, "name": TurnCompaction.NAME, "input": {}},
                    ]},
                    {
                        "role": "tool", "tool_call_id": TurnCompaction.NAME,
                        "name": TurnCompaction.NAME, "content": rendered,
                    },
                    *(
                        message for message in self._conversation[1:]
                        if message["role"] == "user" and not message.get("images")
                    ),
                ]
                self._answered_through = min(self._answered_through, 1)
            self._replaced_tool_results.clear()
            return
        if not self.transcript_service.read():
            logger.warning(
                "[ContextLimit] %s tokens against a %s window on turn %s (%s) — no steps and no "
                "history to compact, letting it out",
                limit.measured or "?", limit.window or "?", self.turn_id, self.channel,
            )
            raise limit
        logger.warning(
            "[ContextLimit] %s tokens against a %s window — thread compaction before turn %s on %s",
            limit.measured or "?", limit.window or "?", self.turn_id, self.channel,
        )
        self._compact_thread()
        self._conversation = []
        self._replaced_tool_results.clear()

    def _compact_thread(self) -> None:
        self.compaction_tokens_saved = None
        self.push_websocket(TurnSignal.compacting(self))
        saved: int | None = None
        after_id: int | None = None
        try:
            rendered = self.dispatch_service.dispatch(
                ThreadCompaction.NAME, {"act_summary": "Compacting conversation"},
            )
            head = rendered.splitlines()[0] if rendered else ""
            if head.startswith(f"[{ThreadCompaction.NAME}(status=error"):
                raise CompactionFailed(
                    f"thread compaction failed on turn {self.turn_id} channel={self.channel}: "
                    f"{rendered.strip()}"
                )
            saved = self.compaction_tokens_saved
            checkpoint = self.compaction_service.get() if saved is not None else None
            after_id = checkpoint.compacted_up_to_id if checkpoint is not None else None
        finally:
            self.push_websocket(TurnSignal.compacted(self, saved, after_id))

    def _send_fitting(self) -> "ProviderResponse":
        while True:
            if self.turn_execution_service.should_stop():
                raise _TurnCancelled()
            try:
                response = self._send_with_retry(self._build_request())
            except ContextLimit as limit:
                if self._fail_fresh_looks(limit):
                    continue
                self._context_limit_hits += 1
                if self._context_limit_hits > _CONTEXT_LIMIT_RECOVERY_LIMIT:
                    raise
                if self._context_limit_hits == 1:
                    self._recover_context(limit)
                    self._context_occupied = None
                    continue
                if self._swap_oversized_tool_result():
                    self._context_occupied = None
                    continue
                self._recover_context(limit)
                self._context_occupied = None
                continue
            except (ProviderResponseError, VideoNotAccepted) as failure:
                refused = isinstance(failure, VideoNotAccepted) or failure.rejected(
                    new_file=self._carries_new_file(),
                )
                if not refused or not self._fail_fresh_looks(failure):
                    raise
                continue
            self._context_limit_hits = 0
            self._media_calls.clear()
            self._answered_through = len(self._conversation)
            if self.turn_execution_service.should_stop():
                raise _TurnCancelled()
            return response

    def _settle(self, response: "ProviderResponse") -> bool:
        with self._atomic():
            if self.turn_execution_service.should_stop():
                raise _TurnCancelled()
            nudge = self._owes_nudge() and not self._blocks_waiting()
            if not response.tool_calls:
                if not nudge and self._interrupted_answer is not None and not (response.text or "").strip():
                    response.text, answer_row = self._interrupted_answer
                    formatted = self._format(response.text)
                    if answer_row is not None:
                        self.transcript_service.settle(answer_row)
                        self.current_transcript_id = answer_row
                else:
                    formatted = self._store(response.text, settled=not nudge)
                    if nudge and (response.text or "").strip():
                        self._interrupted_answer = (response.text, self.current_transcript_id)
                self._capture_thinking_trace(response)
            else:
                formatted = self._format(response.text or "")
                if not nudge and not self.config.skip_transcript:
                    self.transcript_service.settle(cast("int", self.current_transcript_id))
            if nudge:
                self.transcript_service.append_input(PLAN_NUDGE, joined=True)
                self._idle_since_nudge = True
            else:
                closed = self.turn_execution_service.finish(TurnExecution.COMPLETED)
                if closed is None and self.execution is not None:
                    raise RuntimeError("the turn's execution could not be closed")
        if nudge:
            self._consume_joined()
            return False
        self._result_text = formatted
        return True

    def _consume_joined(self) -> None:
        rows = Transcript.joined_since(self.channel, self.turn_id, self._consumed_through)
        if not rows:
            return
        anchor = self.current_transcript_id
        if anchor is None:
            raise RuntimeError(f"turn {self.turn_id}: joined messages arrived with no row to file them under")
        self.consumed_joins.setdefault(anchor, []).extend(rows)
        self._consumed_through = cast("int", rows[-1].id)
        for row in rows:
            self._append(self.prompt_service.joined_line(row))

    def _offer_replying_tools(self, rows: Sequence[Transcript]) -> None:
        if not replies_late(self.config.type()):
            return
        for row in rows:
            link = row.tool_call_id
            if link is None or not link.isdecimal():
                continue
            call = ToolCall.get(int(link))
            if call is None:
                continue
            for name in replying_tools(call.tool_name):
                if name not in self.active_tools:
                    self.active_tools.append(name)


    def _send_with_retry(self, request: ProviderRequest) -> ProviderResponse:
        last_exc: Exception | None = None
        attempts = 1 + len(_PROVIDER_RETRY_WAITS_S)
        for attempt in range(1, attempts + 1):
            try:
                return self.provider_service.send(request)
            except (ContextLimit, ProviderTimeoutError, VideoNotAccepted):
                raise
            except Exception as exc:  # noqa: BLE001 — resend policy lives here, not in the provider
                if isinstance(exc, ProviderResponseError) and exc.rejected(new_file=self._carries_new_file()):
                    raise
                last_exc = exc
                if self.provider_service.aborted.is_set() or self.turn_execution_service.should_stop():
                    raise _TurnCancelled() from exc
                logger.warning(
                    "[MessageProcessor] provider attempt %s/%s failed: %s",
                    attempt, attempts, exc,
                )
                if attempt == attempts:
                    break
                wait = _PROVIDER_RETRY_WAITS_S[attempt - 1]
                note = ""
                if isinstance(exc, ProviderResponseError) and exc.retry_after_s is not None:
                    wait = exc.retry_after_s
                    note = " (provider asked)"
                logger.info(
                    "[MessageProcessor] resend %s/%s held for %ss%s", attempt + 1, attempts, wait, note,
                )
                if self._hold_resend_pause(wait):
                    raise _TurnCancelled() from exc
        provider = last_exc.provider if isinstance(last_exc, ProviderResponseError) else ""
        raise ProviderRetriesExhaustedError(
            "The AI provider failed to respond after several attempts. Please try again in a moment.",
            provider=provider,
        ) from last_exc

    def _hold_resend_pause(self, seconds: float) -> bool:
        deadline = time.monotonic() + seconds
        while True:
            if self.turn_execution_service.should_stop():
                return True
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return False
            time.sleep(min(remaining, _RETRY_STOP_POLL_S))

    def _build_request(self) -> ProviderRequest:
        from abilities._registry import AbilityRegistry  # noqa: PLC0415
        tools = AbilityRegistry.build_tools(self)
        thinking_str = self.provider_service.resolve_thinking_mode()
        try:
            level = ThinkingLevel(thinking_str or "low")
        except ValueError:
            level = ThinkingLevel.LOW
        if not self._conversation:
            self._system = self.prompt_service.system_prompt()
        return ProviderRequest(
            system=self._system,
            messages=self._build_messages(),
            type=self.provider_type(),
            tools=tools or None,
            thinking_mode=level,
            cache_prefix=self.config.caches_prefix,
        )

    def provider_type(self) -> ProviderType:
        if self.config.uses_video_provider:
            return ProviderType.VIDEO
        if self.config.uses_vision_provider:
            return ProviderType.VISION
        if self.config.uses_delegate_provider:
            return ProviderType.DELEGATE
        return ProviderType.CHAT

    def _build_messages(self) -> list[dict[str, object]]:
        if not self._conversation:
            content = (
                self.compaction_service.checkpoint(self.prompt_service.user_prompt())
                + self.memory_pointers
                + self.skill_pointers
            )
            images: list[dict[str, str]] = []
            labels: list[str] = []
            image = self.prompt_service.image()
            if image is not None:
                images.append(image)
                labels.append("")
            if self._pending_images:
                images.extend(payload for _, payload in self._pending_images)
                labels.extend(label for label, _ in self._pending_images)
                content += "".join(
                    f"\n{_IN_CONTEXT[_kind(payload)].format(label=label)}"
                    for label, payload in self._pending_images
                )
                self._pending_images = []
            message: dict[str, object] = {"role": "user", "content": content}
            if images:
                message["images"] = images
                message["image_labels"] = labels
            self.turn_compacted_call_id = max(
                (cast("int", call.id) for call in self.tool_call_service.by_exchange()),
                default=self.turn_compacted_call_id,
            )
            self._conversation = [message]
            self._answered_through = 0
            self._replaced_tool_results.clear()
            self._fit_images()
        return list(self._conversation)

    def _append_reply(self, response: "ProviderResponse", text: str) -> None:
        if not text.strip() and not response.tool_calls:
            return
        message: dict[str, object] = {"role": "assistant", "content": text}
        if response.tool_calls:
            message["tool_calls"] = response.tool_calls
        if response.native is not None:
            message["native"] = {"provider": response.provider, "message": response.native}
        self._conversation.append(message)

    def _append(self, content: str) -> None:
        self._conversation.append({"role": "user", "content": content})


    def _store(self, text: str, *, settled: bool) -> str:
        formatted = self._format(text or "")
        if self.config.skip_transcript:
            return formatted
        self.current_transcript_id = self.transcript_service.append_assistant(formatted, settled=settled)
        return formatted

    def _capture_thinking_trace(self, response: "ProviderResponse") -> None:
        if self.config.skip_transcript:
            return
        trace = response.thinking_block
        if not trace:
            return
        transcript_id = (
            self.current_transcript_id
            if self.current_transcript_id is not None
            else self.uid
        )
        if transcript_id is None:
            return
        duration_ms = response.latency_ms or 0
        tokens = response.tokens_thinking or 0
        TranscriptThinking.insert(transcript_id, trace, duration_ms, tokens)

    def _format(self, text: str) -> str:
        if self.config.RENDERS_HTML:
            from services.markup import markdown_to_html, sanitize  # noqa: PLC0415
            return sanitize(markdown_to_html(text))
        return text or ""

    def _guard_runaway(self, text: str) -> None:
        stripped = (text or "").strip()
        if not stripped:
            return
        self._text_emissions[stripped] += 1
        if self._text_emissions[stripped] >= _RUNAWAY_TEXT_LIMIT:
            raise RunAwayLoop(
                f"turn {self.turn_id}: identical response text emitted "
                f"{self._text_emissions[stripped]} times — the model is looping",
            )

    def queue_follow_on(self, name: str, params: dict[str, object]) -> None:
        self._follow_ons.append((name, params))

    def attach_image(self, label: str, path: str, mime_type: str, call_id: int | None) -> None:
        with open(path, "rb") as fh:
            data = base64.b64encode(fh.read()).decode()
        self._pending_images.append((label, {"data": data, "mime_type": mime_type}))
        if call_id is not None:
            self._media_calls[label] = call_id

    def image_limit(self) -> int:
        if self._turn_image_limit is None:
            self._turn_image_limit = self.provider_service.image_limit()
        return self._turn_image_limit

    def video_limit(self) -> int:
        if self._turn_video_limit is None:
            self._turn_video_limit = self.provider_service.video_limit()
        return self._turn_video_limit

    def _fit_images(self) -> None:
        for kind, limit_of in (("image", self.image_limit), ("video", self.video_limit)):
            self._fit_kind(kind, limit_of)

    def _fit_kind(self, kind: str, limit_of: "Callable[[], int]") -> None:
        carrying: list[tuple[dict[str, object], list[object], list[str], list[int]]] = []
        for message in self._conversation:
            images = message.get("images")
            if isinstance(images, list) and images:
                indices = [
                    index
                    for index, payload in enumerate(images)
                    if isinstance(payload, dict) and _kind(cast("dict[str, str]", payload)) == kind
                ]
                if indices:
                    carrying.append((message, images, self._labels(message, images), indices))
        if not carrying:
            return
        limit = limit_of()
        excess = sum(len(indices) for _, _, _, indices in carrying) - limit
        for message, images, labels, indices in carrying:
            if excess <= 0:
                return
            dropped = indices[: min(excess, len(indices))]
            skip = set(dropped)
            content = message.get("content")
            if isinstance(content, str):
                message["content"] = _mark_dropped(content, [(kind, labels[index]) for index in dropped], limit)
            message["images"] = [payload for index, payload in enumerate(images) if index not in skip]
            kept_labels = [label for index, label in enumerate(labels) if index not in skip]
            excess -= len(dropped)
            if message["images"]:
                message["image_labels"] = kept_labels
            else:
                del message["images"]
                message.pop("image_labels", None)

    @staticmethod
    def _labels(message: dict[str, object], images: list[object]) -> list[str]:
        labels = message.get("image_labels")
        if isinstance(labels, list) and len(labels) == len(images):
            return cast("list[str]", labels)
        return [""] * len(images)

    def _flush_images(self) -> None:
        if not self._pending_images:
            return
        self._conversation.append({
            "role": "user",
            "content": "\n".join(
                _IN_CONTEXT[_kind(payload)].format(label=label) for label, payload in self._pending_images
            ),
            "images": [payload for _, payload in self._pending_images],
            "image_labels": [label for label, _ in self._pending_images],
        })
        self._pending_images = []
        self._fit_images()

    def _run_follow_ons(self) -> None:
        while self._follow_ons:
            name, params = self._follow_ons.pop(0)
            rendered = self.dispatch_service.dispatch(name, params)
            if not self._conversation:
                continue
            call_id = f"{name}_{uuid.uuid4().hex}"
            self._conversation.append({
                "role": "assistant", "content": "", "tool_calls": [
                    {"id": call_id, "name": name, "input": params},
                ],
            })
            self._conversation.append({
                "role": "tool", "tool_call_id": call_id, "name": name, "content": rendered,
            })
        if self._conversation:
            self._flush_images()

    def _dispatch_tools(self, tool_calls: list[dict[str, object]]) -> None:
        for call in tool_calls:
            if self.turn_execution_service.should_stop():
                raise _TurnCancelled()
            name = cast("str", call["name"])
            self._conversation.append({
                "role": "tool",
                "tool_call_id": call["id"],
                "name": name,
                "content": self.dispatch_service.dispatch_model_call(name, cast("dict[str, object]", call["input"])),
            })
        self._run_follow_ons()


    def _post_turn(self) -> None:
        role = self.config.role
        try:
            if role == "user" and self.channel == Channel.USER:
                self._voice_presynthesis()
        except Exception as exc:  # noqa: BLE001 — post-turn work must never fail the turn
            logger.warning("[post_turn] %s handler failed (isolated): %s", role, exc)
        try:
            self._mark_project_summary_pending()
        except Exception as exc:  # noqa: BLE001
            logger.warning("[post_turn] project-summary handler failed (isolated): %s", exc)

    def _mark_project_summary_pending(self) -> None:
        execution = self.turn_execution_service.latest_for_turn()
        if execution is None or execution.state != TurnExecution.COMPLETED:
            return
        thread = ThreadRow.of(self.channel, self.turn_id)
        if thread is None or thread.project_id is None:
            return
        Project.mark_summary_pending(thread.project_id, thread.user_id)

    def _close_browser_tab(self) -> None:
        if self.uid is None:
            return
        try:
            close_session(self.uid)
        except Exception:  # noqa: BLE001 — the turn is already terminal; log, never raise
            logger.exception("[MessageProcessor] %s turn %s: closing its browser tab failed", self.channel, self.turn_id)

    def _report_to_caller(self, answer: str) -> None:
        try:
            reply_to_caller(self.channel, self.turn_id, answer)
        except Exception:  # noqa: BLE001 — the turn is already terminal; log, never raise
            logger.exception("[MessageProcessor] %s turn %s: reply to its caller failed", self.channel, self.turn_id)

    def _voice_presynthesis(self) -> None:
        settle_id = self.current_transcript_id
        if settle_id is None:
            return
        from services.voice_transcript_service import VoiceTranscriptService  # noqa: PLC0415
        Thread(
            target=VoiceTranscriptService.instance().synthesize_settled,
            args=(settle_id,), daemon=True,
        ).start()

    def _setup(self) -> None:
        self.memory_pointers = (
            self.prompt_service.memory_pointers() if self.config.memory_seed else ""
        )
        self.skill_pointers = (
            self.prompt_service.skill_pointers() if self.config.memory_seed else ""
        )
        self.active_tools = list(self.config.always_available or [])
        if holds(self.agent):
            self.active_tools.append(MessageParentAbility.NAME)
        anchor = self.transcript_service.anchor_row()
        if anchor is not None:
            self._offer_replying_tools([anchor])
        self._read_thread_settings()
        self._preemptive_compaction()
        self._seed_turn_zero()
        if anchor is not None:
            follow_on = reply_follow_on(anchor, cast("int | None", self.metadata.get("response_id")))
            if follow_on is not None:
                self.queue_follow_on(*follow_on)
                self._run_follow_ons()

    def _preemptive_compaction(self) -> None:
        if self.config.suppress_history:
            return
        thread = ThreadRow.of(self.channel, self.turn_id)
        if thread is None or thread.context_size is None:
            return
        if thread.context_size <= _PREEMPTIVE_COMPACTION_AT:
            return
        logger.info(
            "[MessageProcessor] turn %s: thread sits at %s of its window from the last "
            "kept response — compacting before the first send",
            self.turn_id, round(thread.context_size, 4),
        )
        self._compact_thread()

    def _read_thread_settings(self) -> None:
        thread = ThreadRow.of(self.channel, self.turn_id)
        if thread is None:
            self.provider_id = cast("int | None", self.metadata.get("provider_id"))
            return
        self.provider_id = cast("int | None", ProviderCacheService.chat_provider(self.config.user_id, thread.provider_id).get("id"))
        if self.provider_id is not None and self.provider_id != thread.provider_id:
            ThreadRow.set_settings(self.channel, self.turn_id, self.provider_id, thread.thinking_level)
        level = thread.thinking_level
        self.thinking_override = level if level in {item.value for item in ThinkingLevel} else None

    def _seed_turn_zero(self) -> None:
        self.seeding_turn_zero = True
        try:
            attachments = list(self._placed_attachments)
            if attachments:
                from concurrent.futures import ThreadPoolExecutor  # noqa: PLC0415
                with ThreadPoolExecutor(max_workers=min(len(attachments), 8)) as pool:
                    list(pool.map(self._seed_upload_attachment, attachments))
        finally:
            self.seeding_turn_zero = False

    @classmethod
    def place_uploads(cls, paths: list[str]) -> list[str]:
        import os

        from services.tmp_storage import TMP_PATH_PREFIX
        from services.file_mapper_service import FileMapperService
        from services.file_parser_service import FileParserService

        placed: list[str] = []
        for path in paths:
            real = os.path.realpath(path)
            if not real.startswith(TMP_PATH_PREFIX) or not os.path.isfile(real):
                logger.warning("[MessageProcessor] refusing attachment outside tmp sandbox: %s", path)
                continue
            basename = re.sub(r"^chalie_([0-9a-f]{8}_)?", "", os.path.basename(real)) or os.path.basename(real)
            saved_path = FileParserService().place(real, name=basename, subdir="uploads")
            try:
                os.unlink(real)
            except OSError:
                logger.warning("[MessageProcessor] staged attachment not cleaned up: %s", real)
            placed.append(os.path.relpath(saved_path, FileMapperService.get_documents_path()))
        return placed

    def _seed_upload_attachment(self, saved_path: str) -> None:
        import mimetypes

        from services.pdf_image import is_pdf  # noqa: PLC0415

        mime = mimetypes.guess_type(saved_path)[0] or ""
        pdf = is_pdf(saved_path)
        if mime.startswith("image/") or pdf:
            from abilities.vision import VisionAbility, vision_params  # noqa: PLC0415

            kind = "PDF" if pdf else "image"
            self.dispatch_service.dispatch(
                VisionAbility.NAME,
                vision_params(
                    self, saved_path, f"The user attached this {kind} to their message."
                ),
            )
            return

        from services.file_parser_service import FileParserService

        try:
            FileParserService().index(saved_path)
        except Exception:  # noqa: BLE001 — indexing is derived; the turn outlives it
            logger.exception(
                "[MessageProcessor] indexing %s failed for turn-zero dispatch", saved_path,
            )

        self.dispatch_service.dispatch("read", {"source": saved_path})

    def _maybe_fire_gist(self) -> None:
        try:
            if not self.gist_service.bulk_get(self.channel, [self.turn_id]):
                from services.thread_gist_message_processor import maybe_ingest_gist  # noqa: PLC0415
                maybe_ingest_gist(self.channel, self.turn_id, self.config.type_value())
        except Exception as exc:  # noqa: BLE001 — labeling is best-effort; never fail the turn
            logger.warning("[MessageProcessor] gist ingest skipped for turn %s: %s", self.turn_id, exc)
