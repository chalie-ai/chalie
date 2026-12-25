# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import json
import logging
import sqlite3
import threading
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import NamedTuple, cast
from unittest.mock import patch


import services.vault_service as _vault_mod
from abilities.find_tools import FindToolsAbility
from configs.channels.browser_agent import BrowserAgentConfig
from configs.channels.code_agent import CodeAgentConfig
from configs.channels.pim_agent import PimAgentConfig
from configs.channels.search_agent import SearchAgentConfig
from configs.enums.channels import Channel, delegate_agent_id
from configs.enums.policy_channel import PolicyChannel
from contracts.constants.auth import MASTER_USER_ID
from controllers.message_processor import MessageProcessor
from models.agent import Agent
from models.provider_request import ProviderRequest
from models.provider_response import ProviderResponse
from models.turn_execution import TurnExecution
from services.processor_config import ProcessorConfig
from services.tool_call_service import ToolCallService
from services.vault_service import _vault_state
from services.websocket import Websocket
from tests.helpers import SCRIPTED_LABEL, is_label_request

BUILD_CLIENT = "services.provider_service.build_client"

USER = Channel.USER.value
WAIT_S = 15.0

EARLIER_AGENTS = 100

_DELEGATE_CONFIGS: dict[str, Callable[[int, PolicyChannel], ProcessorConfig]] = {
    "search": SearchAgentConfig,
    "browser_agent": BrowserAgentConfig,
    "code_agent": CodeAgentConfig,
    "pim_agent": PimAgentConfig,
}
ROUTES = ("chat", "subtask_agent", "background", "gist", *_DELEGATE_CONFIGS)


def delegate_channel(tool_name: str) -> str:
    return _DELEGATE_CONFIGS[tool_name](MASTER_USER_ID, PolicyChannel.CHAT).channel


def tool(name: str, **params: object) -> dict[str, object]:
    return {"name": name, "input": params}


def loads(*names: str) -> dict[str, object]:
    return tool(FindToolsAbility.NAME, query=list(names))


def calls(*tools: dict[str, object]) -> ProviderResponse:
    return ProviderResponse(text="", model="m", tool_calls=list(tools))


def text(answer: str) -> ProviderResponse:
    return ProviderResponse(text=answer, model="m", tool_calls=None)


class Held:
    """A script entry that holds its turn's provider call until the test releases
    it, then answers with *outcome* — or raises it, for a failing call."""

    _GATE_TIMEOUT_S = 10.0

    def __init__(self, outcome: ProviderResponse | Exception, then: Callable[[], None] | None = None) -> None:
        self._outcome = outcome
        self._then = then
        self.entered = threading.Event()
        self.gate = threading.Event()
        self.opened = False
        self.thread: threading.Thread | None = None

    def __call__(self) -> ProviderResponse:
        self.thread = threading.current_thread()
        self.entered.set()
        self.opened = self.gate.wait(timeout=self._GATE_TIMEOUT_S)
        if self._then is not None:
            self._then()
        if isinstance(self._outcome, Exception):
            raise self._outcome
        return self._outcome


class ProcessDeath(BaseException):
    """The process dying mid-call, raised from a provider call: no
    ``Exception``, so nothing in the turn catches it."""


@contextmanager
def process_deaths_expected() -> Iterator[None]:
    previous = threading.excepthook

    def hook(args: threading.ExceptHookArgs) -> None:
        if args.exc_type is not ProcessDeath:
            previous(args)

    threading.excepthook = hook
    try:
        yield
    finally:
        threading.excepthook = previous


Entry = ProviderResponse | Callable[[], ProviderResponse]


class Request(NamedTuple):
    """One provider call as the provider saw it."""

    route: str
    text: str
    tools: frozenset[str]
    system: str = ""
    definitions: tuple[dict[str, object], ...] = ()

    def definition(self, tool_name: str) -> dict[str, object] | None:
        return next((d for d in self.definitions if d.get("name") == tool_name), None)


def _as_read(request_text: str) -> str:
    out: list[str] = []
    for message in json.loads(request_text):
        content = message.get("content")
        if isinstance(content, str):
            out.append(content)
        else:
            out.extend(str(part.get("text", "")) for part in content or [] if isinstance(part, dict))
    return "\n".join(out)


def _shape(dto: ProviderRequest) -> tuple[str, frozenset[str]]:
    return json.dumps(dto.messages, default=str), frozenset(str(t["name"]) for t in dto.tools or [])


class ChannelProvider:
    """Answers each provider call from the script of the channel that made it, so
    the order the threads reach the provider in cannot change what any is told."""

    _TERMINAL = ProviderResponse(text="", model="overflow", tool_calls=None)
    _NOTHING_NEW = ProviderResponse(text="nothing new", model="overflow", tool_calls=None)

    def __init__(self, **scripts: list[Entry]) -> None:
        unknown = set(scripts) - set(ROUTES)
        if unknown:
            raise ValueError(f"no such route: {sorted(unknown)}; routes are {ROUTES}")
        self._scripts = {route: list(script) for route, script in scripts.items()}
        self._held = [e for script in self._scripts.values() for e in script if isinstance(e, Held)]
        self._heads = {
            route: config(MASTER_USER_ID, PolicyChannel.CHAT).system_prompt.splitlines()[0]
            for route, config in _DELEGATE_CONFIGS.items()
        }
        self._lock = threading.Lock()
        self.requests: list[Request] = []

    def get_context_limit(self) -> int:
        return 200000

    def abort(self) -> None:
        ...

    def route(self, dto: ProviderRequest) -> str:
        return self._route(dto, *_shape(dto))

    def _route(self, dto: ProviderRequest, text: str, names: frozenset[str]) -> str:
        for route, head in self._heads.items():
            if dto.system.startswith(head):
                return route
        if is_label_request(dto):
            return "gist"
        if "find_tools" not in names:
            return "background"
        if "Task from Chalie" in text:
            return "subtask_agent"
        return "chat"

    def send(self, dto: ProviderRequest) -> ProviderResponse:
        text, names = _shape(dto)
        route = self._route(dto, text, names)
        with self._lock:
            self.requests.append(Request(route, text, names, dto.system, tuple(dto.tools or ())))
            script = self._scripts.get(route)
            if not script:
                return {"background": self._NOTHING_NEW, "gist": SCRIPTED_LABEL}.get(route, self._TERMINAL)
            entry = script.pop(0)
        return entry() if callable(entry) else entry

    def texts(self, route: str) -> list[str]:
        with self._lock:
            return [r.text for r in self.requests if r.route == route]

    def systems(self, route: str) -> list[str]:
        with self._lock:
            return [r.system for r in self.requests if r.route == route]

    def read(self, route: str) -> list[str]:
        return [_as_read(t) for t in self.texts(route)]

    def offered(self, route: str) -> list[frozenset[str]]:
        with self._lock:
            return [r.tools for r in self.requests if r.route == route]

    def definitions(self, route: str, tool_name: str, said: str) -> list[dict[str, object] | None]:
        with self._lock:
            return [r.definition(tool_name) for r in self.requests if r.route == route and said in r.text]

    def last(self, route: str) -> Request:
        with self._lock:
            return next(r for r in reversed(self.requests) if r.route == route)

    def unused(self) -> dict[str, int]:
        with self._lock:
            return {route: len(script) for route, script in self._scripts.items() if script}

    def release_all(self) -> None:
        for held in self._held:
            held.gate.set()


def turn_threads() -> list[threading.Thread]:
    return [
        t for t in threading.enumerate()
        if t.name == "thread-gist" or t.name.startswith(("turn-", "memory-step-"))
    ]


def drain(timeout_s: float = WAIT_S) -> None:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        pending = turn_threads()
        if not pending:
            return
        for t in pending:
            t.join(timeout=max(0.0, deadline - time.monotonic()))
    leftover = [t.name for t in turn_threads()]
    assert not leftover, f"still running after {timeout_s:.0f}s: {leftover}"


@contextmanager
def patched(provider: ChannelProvider) -> Iterator[None]:
    with patch(BUILD_CLIENT, return_value=provider):
        try:
            yield
        finally:
            provider.release_all()
            drain()


def wait(event: threading.Event, what: str) -> None:
    assert event.wait(timeout=WAIT_S), f"timed out after {WAIT_S:.0f}s waiting for {what}"


def begin(config: ProcessorConfig, raw_input: str, turn_id: int = -1) -> MessageProcessor:
    mp = MessageProcessor(config, turn_id=turn_id, raw_input=raw_input)
    mp.begin()
    return mp


class WarningWatch(logging.Handler):
    """A real logging handler that notes every WARNING-or-worse record it is given
    and, when given *on_warning*, runs it on the thread that warned."""

    def __init__(self, on_warning: Callable[[], None] | None = None) -> None:
        super().__init__(level=logging.WARNING)
        self._on_warning = on_warning
        self.records: list[logging.LogRecord] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.records.append(record)
        if self._on_warning is not None:
            self._on_warning()


@contextmanager
def watching_warnings(
    on_warning: Callable[[], None] | None = None, source_name: str = ToolCallService.__module__,
) -> Iterator[WarningWatch]:
    watch = WarningWatch(on_warning)
    source = logging.getLogger(source_name)
    source.addHandler(watch)
    try:
        yield watch
    finally:
        source.removeHandler(watch)


class RecordingClient:
    """A real socket-registry subscriber: implements the registry's ``send(str)``
    Protocol and captures every broadcast frame."""

    def __init__(self, on_frame: Callable[[dict[str, object]], None] | None = None) -> None:
        self.frames: list[dict[str, object]] = []
        self._on_frame = on_frame

    def close(self) -> None:
        ...

    def send(self, data: str) -> None:
        frame = json.loads(data)
        self.frames.append(frame)
        if self._on_frame is not None:
            self._on_frame(frame)


@contextmanager
def listening(on_frame: Callable[[dict[str, object]], None] | None = None) -> Iterator[RecordingClient]:
    listener = RecordingClient(on_frame)
    Websocket._connect(listener, 1)
    try:
        yield listener
    finally:
        Websocket._disconnect(listener)


def _forget_vault() -> None:
    _vault_state.dek = None
    _vault_mod._vault_service_instance = None


def run_turn(
    provider: ChannelProvider,
    config: ProcessorConfig,
    raw_input: str,
    on_frame: Callable[[dict[str, object]], None] | None = None,
    turn_id: int = -1,
) -> tuple[MessageProcessor, list[dict[str, object]]]:
    with listening(on_frame) as listener, patched(provider):
        mp = begin(config, raw_input, turn_id)
        mp.result()
        provider.release_all()
        drain()
    return mp, listener.frames


def calls_of(db: sqlite3.Connection, tool_name: str) -> list[sqlite3.Row]:
    return db.execute(
        "SELECT id, state, result, ended_at, created_at FROM tool_calls WHERE tool_name = ? ORDER BY id",
        (tool_name,),
    ).fetchall()


class Child(NamedTuple):
    """The turn a subagent runs: the channel of its own, and its turn there."""

    channel: str
    turn_id: int


def child(db: sqlite3.Connection, kind: str, call_id: int) -> Child:
    rows = db.execute(
        "SELECT channel, turn_id FROM transcript WHERE tool_call_id = ? ORDER BY id", (str(call_id),),
    ).fetchall()
    found = next(
        (r for r in rows if delegate_agent_id(r["channel"]) is not None and r["channel"].rpartition(":")[0] == kind),
        None,
    )
    assert found is not None, f"no {kind} subagent's turn carries call {call_id}"
    return Child(cast("str", found["channel"]), cast("int", found["turn_id"]))


def agent_number(channel: str) -> int:
    agent_id = delegate_agent_id(channel)
    assert agent_id is not None, f"{channel} is no subagent's own channel"
    agent = Agent.by_id(agent_id)
    assert agent is not None and agent.channel == channel, f"no agents row runs on {channel}"
    return agent.agent_id


def replies(db: sqlite3.Connection, call_id: int, channel: str = USER) -> list[sqlite3.Row]:
    return db.execute(
        "SELECT content, turn_id, joined FROM transcript "
        "WHERE channel = ? AND role = 'user' AND tool_call_id = ? ORDER BY id",
        (channel, str(call_id)),
    ).fetchall()


def linked_rows(db: sqlite3.Connection, channel: str) -> list[sqlite3.Row]:
    return db.execute(
        "SELECT role, content, turn_id, tool_call_id FROM transcript "
        "WHERE channel = ? AND tool_call_id IS NOT NULL ORDER BY id",
        (channel,),
    ).fetchall()


def assistant_texts(db: sqlite3.Connection, channel: str, turn_id: int) -> list[str]:
    return [
        cast("str", r["content"]) for r in db.execute(
            "SELECT content FROM transcript WHERE channel = ? AND turn_id = ? AND role = 'assistant' ORDER BY id",
            (channel, turn_id),
        ).fetchall()
    ]


def execution(channel: str, turn_id: int) -> TurnExecution:
    found = TurnExecution.latest(channel, turn_id)
    assert found is not None, f"no turn execution for {channel} turn {turn_id}"
    return found


def messages(thread: dict[str, object]) -> list[dict[str, object]]:
    return cast("list[dict[str, object]]", thread["messages"])
