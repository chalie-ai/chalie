# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""MessageProcessor — the single MP-spine orchestrator (§1.1).

The one class that drives an LLM turn end-to-end. Every rule the spine is built
on lands here:

* **Rule 1** — this is the *sole* orchestrator; nothing else sequences a turn.
* **Rule 2** — the constructor only wires instances and flags (Critical 2 / I2:
  zero DB, zero WS, zero side-effects at construction — the ctor is inert).
* **Rules 3–4** — every LLM-tracking coordinating service is constructed with
  ``self`` and only ever reaches another service through ``self.mp.<service>``;
  this controller is the hub, the services are spokes, and no spoke talks to
  another spoke directly.
* **Rules 5–9** — every DB-stored, LLM-touching object is a model reached through
  a service (SQL only in Model/Query), every external effect (WS emit) fires from
  those services, and this controller never emits WS itself. The terminal-state
  frame and (on a crash) the user-facing crash toast are both broadcast by
  :meth:`TurnExecutionService.finish`, not from here; this controller only
  holds back the frames pushed inside one of its own transactions until that
  transaction commits.

**The process/begin/_step contract (Dylan's ruling, §4.3):**

``process()`` (the single public entrypoint, Critical 1) constructs the inert
instance, calls ``begin()``, then returns the instance. ``begin()`` runs the
synchronous side-effects — atomic per-channel turn-id allocation + input row +
execution-row open, all inside one single-writer ``BEGIN IMMEDIATE`` transaction
(§6.8) — then fires a daemon thread running ``_drive`` and returns immediately
(it does **not** join). Because the execution row is opened synchronously before
the thread spawns, ``mp.execution`` is populated the moment ``process()``
returns: a POST handler reads the WORKING execution handle instantly and live
output then streams over WS, while fire-and-forget callers (scheduler) read the
allocated id off ``mp.metadata``.

The model and thinking level are read per-turn in ``_setup`` (after ``begin()``
has allocated ``turn_id`` and written the input row) from the turn's own thread
row. A model that is unset or no longer configured falls back to the default,
which is then stored on the thread. ``medium``/``high`` becomes the thinking
override; ``auto`` leaves it unset so the deliberation gate decides normally.

``_step()`` is the **recursive** step loop: send → (compact-and-continue on
over-cap) → store the call's own assistant row → dispatch tool calls →
recurse; it bottoms out when the model returns a call with no tool calls, or
one that answered while its only calls closed the last open tasks of its
plan. ``_settle()`` then stores (or, for the latter, stamps) that call's row
and, in the same transaction, either ends the turn — the only row settled —
or, for an open plan with nothing queued behind it, writes the plan nudge
into the turn and steps again. A message sent meanwhile never joins the
turn: it waits in the queue and, when the turn ends, opens its own turn
(:meth:`drain`). The
loop runs on the daemon thread ``begin()`` starts; every recursive call is
synchronous within that thread. Synchronous text-consumers (delegate abilities, mcp_server, the
user-synthesis generator) call ``process()`` then ``result()`` to join the
thread and read the final text.
"""

from __future__ import annotations

import json
import logging
import re
import time
from collections import Counter
from collections.abc import Callable, Iterator, Sequence
from concurrent.futures import Future
from contextlib import contextmanager
from dataclasses import dataclass, field
from functools import partial
from threading import Thread, get_ident
from typing import TYPE_CHECKING, Literal, Protocol, cast, overload

from abilities._delegate import agent_config, replies_late, reply_to_caller, replying_tools
from abilities.thread_compaction import ThreadCompaction
from abilities.message_parent import MessageParentAbility, ended_on_message_parent, holds, waiting_reminder
from abilities.message_subagent import awaits_reply
from abilities.plan import PlanAbility, plans
from configs.channels import config_for
from configs.channels.user import UserConfig
from configs.enums.channels import Channel, delegate_type
from configs.enums.config_type import ConfigTypeEnum
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from configs.enums.provider_type import ProviderType
from configs.enums.thinking_level import ThinkingLevel
from exceptions import (
    AgentStopped,
    ContextLimit,
    EmptyCompletionLoop,
    ProviderResponseError,
    ProviderRetriesExhaustedError,
    RunAwayLoop,
    StepCapExceeded,
    ThreadArchived,
    VaultLockedError,
)
from models.agent import Agent
from models.plan_task import PlanTask
from models.provider_request import ProviderRequest
from models.message_queue import MessageQueue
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
from services.llm_log_service import LlmLogService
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

#: Provider resend schedule. The turn's first send is immediate; each retry after
#: it waits the entry its number names, doubling from 1 s (retry 1) to 512 s
#: (retry 10) — about seventeen minutes of waiting in all, which outlasts a model
#: server coming back up after a restart where three back-to-back attempts did
#: not. The ladder IS the budget: one first attempt plus one send per entry.
_PROVIDER_RETRY_WAITS_S: tuple[float, ...] = (
    1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0,
)

#: How often a resend pause re-reads the turn's stop flag. Stop and cancel are a
#: DB row written from another thread (:meth:`TurnExecutionService.should_stop`),
#: and the provider's ``aborted`` event fires only for a call IN FLIGHT — between
#: attempts nothing is — so a pause is held in slices this long rather than slept
#: whole: a Stop pressed four minutes into the 512-second pause ends it within one
#: slice.
_RETRY_STOP_POLL_S = 1.0

#: Runaway-loop thresholds. A turn has no default iteration cap, so a model stuck
#: re-emitting the same tool call or the same prose would loop until the context
#: caps out. The same (tool, params) invoked this many times, or the same
#: non-empty response text emitted this many times, within one turn_execution
#: trips a loud ``RunAwayLoop`` (a CRASHED turn).
_RUNAWAY_TOOL_CALL_LIMIT = 5
_RUNAWAY_TEXT_LIMIT = 3

#: Empty-completion steers granted before the turn trips ``EmptyCompletionLoop``
#: (a CRASHED turn): a completion with no tool calls and no text, on a turn with
#: no tool activity at all, is steered into a retry — the steer text enters the
#: next request body, since without it the re-send would be byte-identical.
_EMPTY_COMPLETION_STEER_LIMIT = 2
_EMPTY_COMPLETION_STEER = (
    "Your previous reply was empty — no message and no tool calls. An empty "
    "reply is never a valid answer. Address the user's request now: call the "
    "tools you need, or write your reply."
)

#: The message written as a joined input row into a turn whose exchange would
#: end with its plan still open (:meth:`MessageProcessor._owes_nudge`) — the
#: only row that joins a working turn now, since a person's message waits in
#: the queue instead. The exchange is nudged again only once a step after the
#: nudge has called a tool other than the plan.
_PLAN_NUDGE = (
    "Your session was interrupted, continue where you left off. "
    "If there is nothing left to do mark every open task in your plan as done or cancelled"
)
#: The statuses that close a plan task; a task in any other is still open.
_CLOSED_TASK = (PlanTaskStatus.DONE, PlanTaskStatus.CANCELLED)

#: Consecutive ``ContextLimit`` hits a single turn may recover from before the
#: error is allowed out. Compaction is the only lever, so a hit that survives it
#: will survive the next one too — recursing past this is an infinite loop, not
#: persistence.
_CONTEXT_LIMIT_RECOVERY_LIMIT = 3

#: The occupancy a kept step's answer has to reach for the turn to compact before
#: its NEXT send. An answer at or over this share of the window is kept, stored and
#: spoken like any other — nothing is ever discarded for being full, and only a
#: provider refusal raises ``ContextLimit`` out of a send. What the point decides is
#: only whether the next request gets built out of the compacted history: a turn
#: carrying an answer at the edge has nothing left to send into.
_STEP_COMPACTION_AT = 0.9

#: How the room left in the window is compared with the turn's step-to-step growth:
#: compact once the room is no greater than this many steps' worth of growth. Two
#: steps is what leaves the next send and its buffer, and it lets the growth set the
#: point — a turn growing 5% a step compacts at 90% used, one growing 15% at 70%.
_GROWTH_MARGIN_STEPS = 2

#: The fraction of the window a thread may be sitting at and still be opened
#: without a fold. A fresh exchange on a thread above this compacts the thread
#: before the model sees the exchange at all: the growth check (:data:
#: ``_GROWTH_MARGIN_STEPS``) only ever fires once a send has landed, and the
#: first send of a new exchange on a thread already at the edge is the one most
#: likely to be refused. Below the turn's compaction point (:data:
#: ``_STEP_COMPACTION_AT``) on purpose — the fold happens while there is still
#: room to fold in.
_PREEMPTIVE_COMPACTION_AT = 0.85

#: A response line written in the act trail's own call notation —
#: ``[tool_name] {params}`` (``PromptService.act_trail``): the model copying the
#: trail's format into its text, not prose for the user.
_ECHOED_CALL = re.compile(r"^\[(\w+)\] \{")


def _without_echoed_calls(text: str, tool_calls: list[dict[str, object]]) -> str:
    """The response text without the lines that echo one of its own tool calls
    in the act trail's notation — so an echo is never stored, spoken, or taken
    for the prose that answers a turn. Unchanged when it echoes none."""
    names = {call["name"] for call in tool_calls}
    lines = (text or "").splitlines()
    kept = [line for line in lines if not ((match := _ECHOED_CALL.match(line.strip())) and match[1] in names)]
    return text if len(kept) == len(lines) else "\n".join(kept).strip()


def _queued_config(channel: str) -> ProcessorConfig:
    """The config the turn of a message queued on ``channel`` runs on: a
    subagent's on its own channel (:func:`agent_config`), or — on any other
    channel holding a queued message — the one whose config declares the
    channel, looked up over every routing type (:func:`config_for`). A
    message queued anywhere else cannot open its turn."""
    agent = AgentService.of_channel(channel)
    if agent is not None:
        return agent_config(agent)
    for config_type in ConfigTypeEnum:
        try:
            config = config_for(config_type)
        except ValueError:
            continue
        if config.channel == channel:
            return config
    raise ValueError(f"no config opens the turn of a message queued on {channel}")


def _working(channel: str, agent: Agent | None) -> bool:
    """Whether a turn works on ``channel``: its execution is open, or the
    subagent the channel belongs to (``agent``) is running — a spawn's turn
    runs before its execution opens."""
    return TurnExecution.open_on(channel) is not None or (agent is not None and agent.status == Agent.RUNNING)


def _lane_busy(channel: str, thread_id: int, type_: str | None, agent: Agent | None, role: str) -> bool:
    """Whether a message may not open a turn on the (channel, thread_id)
    lane right now. A subagent's own channel is one lane: busy while the
    subagent runs, the way :func:`_working` sees it. Any other lane is busy
    while an execution of ``type_`` still runs there — lane X, any execution
    of turn X; lane 0 — a new thread — never. A lane with no type —
    an outside agent's — is busy while a turn that ``role`` opened runs on
    its channel, so the memory step after a turn, which has its own role,
    never holds the next message back."""
    if agent is not None:          # a subagent's own channel: one lane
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


class _ExternalAgentConfig(Protocol):
    """The external-agent config surface ``_disclose_to_human`` reads — declared
    structurally so the loop-in-human branch stays typed without importing the
    concrete config (Rule 4: the controller depends on shape, not identity)."""

    _agent_name: str
    _project: str
    _loop_in_human: bool


class MessageProcessor:
    """Drives one LLM turn (§1.1). Constructed inert; run via :meth:`process`."""

    #: Highest ``tool_calls.id`` folded into ``turn_compaction`` — the marker of
    #: this turn's last turn compaction. The act trail (a ``PromptService`` read)
    #: and the next fold's body both start above it, so a folded step — with the
    #: prose and the thinking made around it — leaves the prompt. Read from
    #: another class, so it is not private, and declared on the class with its
    #: empty default: every processor has one, including one built without
    #: ``__init__``, and a prompt on such a processor floors at nothing folded.
    turn_compacted_call_id: int | None = None

    def __init__(
        self,
        config: ProcessorConfig,
        turn_id: int = -1,
        raw_input: str = "",
        metadata: dict[str, object] | None = None,
    ) -> None:
        """Wire instances and flags only — no DB, no WS, no side-effects (I2).

        ``turn_id`` is the caller's request: ``-1`` opens a fresh thread;
        a real id (``>= 0``) forks a reply into that existing thread. The
        allocated id is resolved later, synchronously, inside :meth:`begin`."""
        self.config = config
        self.raw_input = raw_input
        self.metadata: dict[str, object] = metadata if metadata is not None else {}
        self.channel: str = config.channel
        self.turn_id: int = turn_id
        self._forked: bool = turn_id != -1

        # Per-turn state, populated synchronously in begin() / on the drive thread.
        self.uid: int | None = None
        self.current_transcript_id: int | None = None
        self.execution: TurnExecution | None = None
        # The ``agents`` row this turn runs as, when a spawn opened it.
        self.agent: Agent | None = None
        # That subagent's turn before this one, when a message opened this
        # turn on its channel (_resume); kept in memory only, never stored.
        self.previous_turn_id: int | None = None
        self.active_tools: list[str] = []
        self.thinking_level: str = "low"
        self.thinking_override: str | None = None
        # The chat model this turn runs on, read from its thread in _setup;
        # None = the default.
        self.provider_id: int | None = None
        # The turn compaction is a turn fact kept in memory only: it goes into the
        # prompt and nowhere else. Nothing is written for it — the fold replaces the
        # turn's own steps, which the user never sees.
        self.turn_compaction: str = ""
        # The marker declared on the class (read across classes); reset per turn.
        self.turn_compacted_call_id = None
        self.seeding_turn_zero: bool = False
        self._placed_attachments: list[str] = []
        self._trigger_channel: str | None = cast("str | None", self.metadata.get("trigger_channel"))
        self._trigger_turn_id: int | None = cast("int | None", self.metadata.get("trigger_turn_id"))
        self._thread: Thread | None = None
        self._result_text: str = ""
        # Stashes the caught exception (if any) so callers can isinstance-check
        # the crash's exception class — the stop_reason string loses that. None
        # on clean turns.
        self.crash_exception: Exception | None = None

        # Runaway-loop guard tallies — scoped to this turn_execution (this
        # instance persists across the whole recursive _step chain). Keyed by
        # identical tool call ``(name, canonical-params)`` and by identical
        # (stripped, non-empty) response text. ``_invocation_key`` is the shared
        # key constructor; ``repeat_call_count`` is the read path used by
        # DispatchService to steer from the second identical call;
        # ``_guard_runaway`` is the only writer.
        self._tool_invocations: Counter[tuple[str, str]] = Counter()
        self._text_emissions: Counter[str] = Counter()
        # Model steps this turn_execution has taken, read against ``config.max_steps``.
        self._model_steps: int = 0

        # Empty-completion guard — scoped to this turn_execution like the tallies
        # above: counts completions with no tool calls and no text on a turn with
        # no tool activity at all.
        self._empty_completions: int = 0
        # This execution's request so far, built at its first send and only
        # ever appended to: a model that reuses its cache only on an exact
        # prefix match would re-read a re-rendered prompt from the start on
        # every step. Emptied when a compaction rewrites the history it opens
        # with, so the next send builds it afresh.
        self._system: str = ""
        self._conversation: list[dict[str, object]] = []
        # Raised when the plan nudge is sent, lowered by a step that calls a
        # tool other than the plan; while raised the exchange is not nudged
        # again.
        self._idle_since_nudge: bool = False
        # Reset by every send that gets through, so it counts consecutive
        # failures to fit rather than a turn's lifetime total — a long turn may
        # legitimately outgrow the window more than once as tools add output.
        self._context_limit_hits: int = 0
        # What the context measured on the last answer this turn kept — the token
        # count the engine itself reported for it, which the step-to-step growth is
        # measured from. Token counts, not fractions: the growth rule is then whole
        # numbers throughout and an exact boundary is never decided by float noise.
        # In memory only, and it never outlives the turn: every compaction forgets
        # it, so the step after one has no growth. None while the turn has no kept
        # answer yet, which is why its first step has none either.
        self._context_occupied: int | None = None

        # The only row joined into this turn while it works is the plan nudge
        # (a person's message waits in the queue instead). The loop takes it in
        # only once a provider call and all its tools have returned: everything
        # up to ``_consumed_through`` has been handed to the model, filed under
        # the assistant row it followed (the act trail renders it there, in the
        # order the model saw it).
        self._consumed_through: int = 0
        self.consumed_joins: dict[int, list[Transcript]] = {}
        # The subagents waiting for this channel's reply when the turn opened,
        # worked out once in _setup and read on every step's input line, so one
        # answered mid-turn stays named until the turn ends; '' when none.
        self.waiting_reminder: str = ""
        # Sends of frames pushed by one thread while it holds an ``_atomic``
        # block, made only once that block commits.
        self._held: tuple[int, list[Callable[[], None]]] | None = None

        # Infrastructure handles.
        self.db = Database()

        # Coordinating services (Rule 3: each holds this mp; Rule 4: they reach
        # one another only through self.mp.<service>).
        self.transcript_service = TranscriptService(self)
        self.tool_call_service = ToolCallService(self)
        self.turn_execution_service = TurnExecutionService(self)
        self.provider_service = ProviderService(self)
        self.compaction_service = CompactionService(self)
        self.dispatch_service = DispatchService(self)
        self.llm_log_service = LlmLogService(self)
        self.prompt_service = PromptService(self)
        self.gist_service = GistService(self)

    # ── websocket ────────────────────────────────────────────────────────────────

    def push_websocket(self, instance: "JsonSerializable | None") -> None:
        """Emit ``instance`` to the frontend, gated by this turn's channel and
        config — the one pre-flight every spine service shares, so no emit site
        re-inlines it (see :meth:`broadcast_as`). Inside :meth:`_atomic` the
        frame is held until the writes it announces commit."""
        self._send(partial(self.broadcast_as, instance, self.channel, self.config))

    def announce(self, instance: "JsonSerializable") -> None:
        """Emit ``instance`` to every surface, whatever this turn's channel — a
        frame about state the whole app shows (an agent's row), not about this
        turn. Held inside :meth:`_atomic` like :meth:`push_websocket`."""
        self._send(partial(Websocket.broadcast, instance))

    def _send(self, emit: "Callable[[], None]") -> None:
        """Make ``emit`` now, or once the ``_atomic`` block this thread holds
        commits."""
        held = self._held
        if held is not None and held[0] == get_ident():
            held[1].append(emit)
            return
        emit()

    @staticmethod
    def broadcast_as(
        instance: "JsonSerializable | None", channel: str, config: "ProcessorConfig | None",
    ) -> None:
        """Emit ``instance`` the way a turn on ``channel`` driven by ``config``
        does — the one place that decides it, shared by :meth:`push_websocket`
        and a cancel addressed to a turn this process does not hold (which knows
        only the row's channel and the config its type resolves to, if any).

        A watchable delegate turn (:func:`delegate_type`) broadcasts
        addressed by its channel, so a surface following it can stream it live.
        Any other turn broadcasts only when its config opts in
        (``BROADCASTS_STATE`` — the ``user`` and ``scheduled`` types) AND carries
        an addressable routing type; an internal channel (no config, or
        ``type_value() is None``) never reaches the wire. Past the gate this is
        a thin pass to ``Websocket.broadcast`` (itself a no-op on ``None`` and
        when nobody is listening)."""
        if delegate_type(channel) is not None:
            Websocket.broadcast(instance, channel=channel)
        elif config is not None and config.BROADCASTS_STATE and config.type_value() is not None:
            Websocket.broadcast(instance)

    @contextmanager
    def _atomic(self) -> Iterator[None]:
        """One ``BEGIN IMMEDIATE`` transaction whose frames reach the wire only
        after it commits: a surface told to refetch mid-transaction would read
        the state from before it. A rollback drops them with the writes they
        announced."""
        sends: list[Callable[[], None]] = []
        self._held = (get_ident(), sends)
        try:
            with self.db.transaction():
                yield
        finally:
            self._held = None
        for emit in sends:
            emit()

    # ── entrypoint ─────────────────────────────────────────────────────────────

    @property
    def fork_view(self) -> bool:
        """True when this turn's history is its own thread's rows (the FORK
        view) rather than every turn on the channel (the MAIN view). Every
        user-channel turn reads its own thread — a fresh message starts one
        clean, a reply continues it; any other channel does only for a reply
        into an existing turn. The history read, the compaction watermark and
        the compactor all key on this one answer, so the rows a checkpoint
        folds and the floor that cuts them never sit on different axes."""
        return self._forked or self.channel == Channel.USER

    @property
    def history_turn_id(self) -> int:
        """The thread the history view and compaction scope read: this turn's
        own, or the turn a background step was triggered by (``trigger_turn_id``)
        when it reads a thread other than the one it writes its rows to."""
        return self.turn_id if self._trigger_turn_id is None else self._trigger_turn_id

    @property
    def origin(self) -> dict[str, object] | None:
        """The interactive turn an ask raised by this turn belongs to, or
        ``None`` when it has none; an ask is made either way.

        A turn is interactive iff its config streams live state
        (``BROADCASTS_STATE``) and it owns a real turn id — exactly the turns
        the interface can render. A nested delegate inherits its caller's
        origin through ``metadata["origin"]``, so the ask names the turn the
        user is on rather than the delegate's own hidden turn."""
        inherited = self.metadata.get("origin")
        if inherited is not None:
            return cast("dict[str, object]", inherited)
        if self.config.BROADCASTS_STATE and self.turn_id != -1:
            return {"type": self.config.type_value(), "turn_id": self.turn_id}
        return None

    @classmethod
    def process(
        cls,
        config: ProcessorConfig,
        raw_input: str = "",
        metadata: dict[str, object] | None = None,
        turn_id: int = -1,
    ) -> MessageProcessor:
        """The single public entrypoint (Critical 1): construct inert, resolve
        the thinking override per-turn in ``_setup`` (read from the transcript
        row written by ``begin``), kick off ``begin()`` (which spawns the drive
        thread), and return the live instance."""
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
        wait: Literal[True],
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
        wait: Literal[False] = False,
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
        wait: bool = False,
    ) -> MessageProcessor | None:
        """The one entrypoint every sender — a person, a subagent — delivers
        a message through: it opens the message as a turn of its own on its
        lane (channel, thread_id), never joining one. ``role`` says who sent
        it. A lane with a turn working, or with a message already waiting,
        takes the message into the queue and returns ``None`` — the next
        message from the same sender into the same lane is appended to the
        waiting row, and an identical repeat is ignored outright. Otherwise
        the turn opens at once, its files linked to the input row it writes;
        the check, any queue write and the new turn's rows — its number,
        input row and execution — share one ``BEGIN IMMEDIATE`` transaction
        with every other deliver and drain, so a message either queues before
        a working turn's end commits, and that end opens it, or finds the
        lane idle after and opens at once. A subagent that ended cancelled or
        failed opens no turn again and takes no message: the same transaction
        raises :class:`~exceptions.AgentStopped` before anything is queued or
        opened. A thread the user archived is dead the same way: a message
        into it — the person's own or any subagent's — raises
        :class:`~exceptions.ThreadArchived` before anything is queued or
        opened, and nothing brings it back but a restore. ``origin`` is the
        sender's surface its prompts land on,
        ``response_id`` the answer row a late reply carries, ``files`` the
        documents-relative paths the message attaches. When it queues, a
        ``message_queue`` signal for the lane goes out after commit when the
        waiting message changes — an identical repeat changes nothing, so it
        emits none. Returns the opened turn, or ``None`` when queued. With
        ``wait`` a message that queues makes the call block until the turn
        that opens it starts, and return that turn; messages that merge into
        one waiting row share its turn, opened on the first caller's config.
        A message that queues on a lane with no turn working — it joined one
        a restart or a failed drain left waiting — opens that lane's oldest
        message at once after commit, since no turn end is coming to do it.
        A message from a config that writes no input row (a hidden-input
        turn) waits as a hidden row and opens hidden. While the vault is
        sealed, every message queues and none opens until login."""
        from services.vault_service import get_vault_service

        mp = cls(
            config, turn_id=thread_id if thread_id > 0 else -1, raw_input=text,
            metadata={"tool_call_id": tool_call_id, "origin": origin, "response_id": response_id},
        )
        waiter: _Waiter | None = None
        queued = idle = False
        with mp._atomic():
            # Read under the write lock: login drains under it too, after the
            # unlock, so it always sees a message queued here while sealed.
            sealed = not get_vault_service().is_unlocked()
            agent = AgentService.of_channel(mp.channel)
            if agent is not None and agent.status in (Agent.CANCELLED, Agent.FAILED):
                raise AgentStopped(agent)
            if thread_id > 0:
                thread = ThreadRow.of(mp.channel, thread_id)
                if thread is not None and thread.archived:
                    raise ThreadArchived(mp.channel, thread_id)
            busy = _lane_busy(mp.channel, thread_id, config.type_value(), agent, role)
            if busy or sealed or MessageQueue.oldest(mp.channel, thread_id) is not None:
                queued, idle = True, not busy
                if MessageQueueService.enqueue(
                    mp.channel, role, thread_id, text, files=files,
                    tool_call_id=tool_call_id, origin=origin, response_id=response_id,
                    hidden=config.skip_input_row,
                ):
                    mp.push_websocket(TurnSignal.message_queue(mp, thread_id))
                if wait:
                    row = MessageQueue.waiting(mp.channel, role, thread_id)
                    assert row is not None
                    waiter = _waiters.setdefault(cast("int", row.id), _Waiter(config))
            else:
                mp._open_turn()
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
        """Open the turn of the oldest message waiting on each lane of
        ``channel`` — per lane, the oldest waiting message opens its turn
        when that lane is idle, one per lane per call: the turn it opens
        drains the next as it ends. Run as every turn ends and, at login, for
        every channel holding one. Each lane's check, its row's removal and
        the new turn's rows share one ``BEGIN IMMEDIATE`` transaction with
        :meth:`deliver`; the opened turn prompts on the origin the row kept
        and carries the answer row it kept, as it would have had it opened at
        once. A subagent that ended cancelled or failed opens no turn again,
        so every message waiting for it is deleted instead. Never raises: a
        failure is logged and rolled back, and the message waits for the
        next turn end or the next login. Returns the last turn it opened, or
        ``None``."""
        mp: MessageProcessor | None = None
        for lane in MessageQueue.lanes(channel):
            opened = cls._drain_lane(channel, lane)
            if opened is not None:
                mp = opened
        return mp

    @classmethod
    def _drain_lane(cls, channel: str, lane: int) -> MessageProcessor | None:
        """The turn opened for the oldest message waiting on the
        (channel, lane) lane, when that lane is idle and one waits — the
        per-lane body of :meth:`drain`. The turn runs on the config of the
        caller waiting on the message when one waits (see :meth:`deliver`),
        else on :func:`_queued_config`, and a reply lane opens as a fork of
        the thread it answers; that caller is handed the opened turn. A
        hidden row opens with no input row, as it would have had it opened
        at once. A message waiting on a lane whose thread the user archived
        opens nothing: every row of that lane is dropped and the caller waiting
        on the peeked one gets :class:`~exceptions.ThreadArchived`, the thread
        taking nothing until it is restored.
        Never raises: a failure is logged and rolled back, the caller waiting
        on the message gets the error instead of waiting forever, and the
        message stays queued for the next turn end, the next message or the
        next login. While the vault is sealed, it opens nothing, so the
        message waits for login. A ``message_queue`` signal for the lane
        goes out after commit when its waiting message is taken off to open
        the turn.
        Returns the opened turn, or ``None``."""
        from services.vault_service import get_vault_service

        if not get_vault_service().is_unlocked():
            return None
        peeked: MessageQueue | None = None
        try:
            peeked = MessageQueue.oldest(channel, lane)
            if peeked is None:
                return None
            waiter = _waiters.get(cast("int", peeked.id))
            config = waiter.config if waiter is not None else _queued_config(channel)
            if peeked.hidden:
                config = config.with_hidden_input()
            mp = cls(config, turn_id=lane if lane > 0 else -1)
            with mp._atomic():
                agent = AgentService.of_channel(channel)
                if agent is not None and agent.status in (Agent.CANCELLED, Agent.FAILED):
                    MessageQueue.filter("channel", channel).delete()
                    return None
                if lane > 0 and (thread := ThreadRow.of(channel, lane)) is not None and thread.archived:
                    # A queued message into an archived thread is dropped: that
                    # lane takes nothing until the user restores the thread.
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

    def begin(self) -> None:
        """Synchronous turn setup, then hand off to the drive thread. The
        turn-id allocation, fork guard and input row land in one single-writer
        transaction — with, for a turn a spawn opened, its ``agents``
        row (``metadata["agent"]``), so a subagent's number exists the moment
        its turn does. That row is written first: its number names the
        subagent's own channel (:attr:`Agent.channel`), which the turn is
        rebound to and opens on as that channel's first turn. Then the
        execution row opens so ``mp.execution`` is set before the thread
        starts. A message that carries files opens through :meth:`deliver`
        or :meth:`drain` instead, which link them inside the same open.
        ``begin()`` never joins — it returns the instant the daemon is
        running. While the vault is sealed, it raises ``VaultLockedError``
        and opens nothing."""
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
        """Write this turn's opening rows inside the caller's transaction: the
        ``agents`` row a spawn carries, the allocated turn id, the fork guard
        and the input row. A spawn on the chat lane passes its caller's model
        and thinking level, and its thread starts on them."""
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
            # turn_id came from a key space the caller owns (schedule id). Its first
            # use opens a MAIN turn; a repeat appends as FORK. Derive forked-ness from
            # existence, never reject — a fresh external key is legitimately new.
            self._forked = self.transcript_service.turn_exists()
        elif self._forked and not self.transcript_service.turn_exists():
            raise ValueError("Invalid turn_id specified")
        self.uid = self._open_input_row()
        level = self.metadata.get("thinking_level")
        if isinstance(level, str) and self._provider_type() is ProviderType.CHAT:
            ThreadRow.set_settings(self.channel, self.turn_id, cast("int | None", self.metadata.get("provider_id")), level)
        self.current_transcript_id = self.uid
        if self.uid is not None:
            self._consumed_through = self.uid

    def _resume(self, agent: Agent | None) -> None:
        """Move ``agent`` — the subagent whose channel this turn opened on, if
        any — onto this turn as running, inside the caller's transaction, so
        the turn and its agent's row land together. A subagent that ended
        cancelled or failed is never resumed: :meth:`deliver` and :meth:`drain`
        turn one away in that same transaction before reaching here, so a move
        that fails here is a broken invariant — it raises, and the transaction
        rolls back.

        ``agent`` still holds the turn it last ran, so before the move that
        turn is kept as :attr:`previous_turn_id`, in memory only: this turn's
        input is read against it (:meth:`PromptService._task`) — beside the
        last message it delivered with ``message_parent``, which this message
        answers, or, when it delivered none, word for word, a steer. It cannot
        be read back later as the latest turn before this one: other turns
        share the subagent's channel."""
        if agent is None:
            return
        self.previous_turn_id = agent.turn_id
        if not Agent.resume(agent.agent_id, self.turn_id):
            current = Agent.by_id(agent.agent_id)
            status = current.status if current is not None else "gone"
            raise RuntimeError(f"subagent #{agent.agent_id} is {status}: no turn of its can open")
        self.agent = Agent.by_id(agent.agent_id)

    def _start(self) -> None:
        """Record the allocated turn id and start the drive thread."""
        self.metadata["turn_id"] = self.turn_id
        self._thread = Thread(target=self._drive, daemon=True, name=f"turn-{self.turn_id}")
        self._thread.start()

    def _open_input_row(self) -> int | None:
        """Write this turn's anchoring input row and return its id — unless the
        config skips it (channels whose input is not a transcript utterance)."""
        if self.config.skip_input_row:
            return None
        return self.transcript_service.append_input(
            self.raw_input,
            tool_call_id=cast("int | None", self.metadata.get("tool_call_id")),
        )

    def _link_files(self, files: list[str]) -> None:
        """Attach each documents-relative path to this turn inside the
        caller's transaction: the absolute path lands in
        ``_placed_attachments`` (the drive thread's turn-zero dispatch reads
        it), and, once the input row exists, the ``transcript_files`` link
        row is written next to it — :meth:`~models.transcript_file.TranscriptFile.link`
        never commits, so it is safe inside the ``BEGIN IMMEDIATE`` block the
        open runs in. No file is copied here: every path is a file that
        already sits in the documents store — a person's uploads are placed
        there by :meth:`place_uploads` before the turn opens."""
        import os

        from models.transcript_file import TranscriptFile
        from services.file_mapper_service import FileMapperService

        for rel in files:
            self._placed_attachments.append(os.path.join(FileMapperService.get_documents_path(), rel))
            if self.uid is not None:
                TranscriptFile(transcript_id=self.uid, path=rel).link()

    def result(self) -> str:
        """Join the drive thread and return the turn's final text — the
        synchronous read for text-consuming callers (delegate abilities, the
        user-synthesis generator). Fire-and-forget callers simply ignore it."""
        if self._thread is not None:
            self._thread.join()
        return self._result_text

    # ── the drive thread ───────────────────────────────────────────────────────

    def _drive(self) -> None:
        """The daemon-thread body: run setup + the recursive step loop until a
        call settles the turn, then run the post-turn work. This is the ONLY
        path that writes a turn's terminal state — COMPLETED through
        :meth:`_settle`, in the same transaction as the turn's terminal row,
        CANCELLED on a mid-turn stop, CRASHED (with the reason) on any other
        exception. The WS lifecycle frame for that terminal state — and, for
        CRASHED, the user-facing crash toast — both fire inside ``finish``
        (Rule 7). A call that would have ended the turn while its plan is
        still open does not settle it: the plan nudge is written into the turn
        and the loop steps again. Only a COMPLETED turn then runs its
        post-turn work and is
        offered to the memory step, and only once its execution row is
        closed: the step is a background turn of its own on this channel, so
        it can never open beside a live loop or a row still marked working,
        and this thread never waits on it. After every ending (completed,
        stopped, crashed) the turn closes the browser tab it opened, then a
        delegate's turn reports its outcome to a caller that did not wait for
        it, the reply carrying the model's raw final text — the reply is
        delivered to the caller's channel as the input of a turn of its own,
        and input rows are raw text — rather than the HTML-formatted result.
        Last, drain opens the oldest waiting message of each idle lane of this
        channel, if any (:meth:`drain`)."""
        answer = ""
        try:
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
            self._post_turn(response.text)
            self._offer_memory_step()
        self._close_browser_tab()
        self._report_to_caller(answer)
        self.drain(self.channel)

    def _step(self) -> "ProviderResponse":
        """One provider step, recursing until the model stops calling tools,
        and returning that last call's response for :meth:`_settle` to store.

        Send through :meth:`_send_fitting` (compacting on ``ContextLimit``)
        → record what the kept answer says of the thread's context
        (:meth:`_record_context_size`) → if the call made no tool calls, add it
        to the conversation and
        return it unstored; otherwise drop any line of its text that echoes
        one of its own calls in the act trail's notation, store its own
        assistant row with settled=0 — empty when the call carried no prose —
        so the call's tool calls and thinking trace anchor to it, add it to the
        conversation, dispatch the calls, and return it if it answered by
        closing its plan (:meth:`_closes_plan`); else recurse. Every recursing
        step counts against ``config.max_steps`` and raises past it. A call that
        ran a tool other than the plan lets the exchange be nudged again
        (:meth:`_owes_nudge`). A retried send writes no row and takes nothing
        in; the empty-completion steer writes no row either and joins the
        conversation with the empty call's thinking trace, the call itself
        left out: the plan nudge is consumed only once a call and all its
        tools have returned. A cancel observed before any
        send aborts the
        whole turn. A cancel requested while a call is in flight aborts that
        call (:meth:`ProviderService._abort_on_stop`), but one whose response
        came back before the abort landed is only observed once it returns —
        the checkpoint in :meth:`_send_fitting` right after it, BEFORE the
        response is stored, is what makes that observation count: without it
        that response is persisted and rendered as if the turn had completed
        normally."""
        response = self._send_fitting()
        self._record_context_size(response)
        tool_calls = response.tool_calls
        if not tool_calls:
            if not (response.text or "").strip() and not self._tool_invocations:
                # The model did NOTHING this turn: no text, no tool calls now,
                # and no tool activity on any earlier step (the tally is
                # populated by every tool-bearing step). Settling would store
                # an empty assistant row and render silence as an answered
                # turn. A turn that DID run tools may still finish silently —
                # background channels end that way by design.
                # A thinking-only response still carries evidence: persist its
                # trace (before the loop guard can raise) and hand it back with
                # the steer, so the retry re-reads it instead of re-deriving blind.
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
            self._append_reply(response, response.text or "")
            return response
        response.text = _without_echoed_calls(response.text, tool_calls)
        self._model_steps += 1
        max_steps = self.config.max_steps
        if max_steps is not None and self._model_steps > max_steps:
            raise StepCapExceeded(f"turn {self.turn_id} exceeded max_steps={max_steps}")
        self._guard_runaway(response.text, tool_calls)
        self._store(response.text, settled=False)
        self._capture_thinking_trace(response)
        self._append_reply(response, response.text)
        self._dispatch_tools(tool_calls)
        if self._closes_plan(response.text, tool_calls):
            return response
        if any(call["name"] != PlanAbility.NAME for call in tool_calls):
            self._idle_since_nudge = False
        # The step is kept and its calls have run, and the line after this is the
        # next send — every path that ENDS the turn returned above, so this is the
        # one place a turn decides to compact before another step, and a final
        # answer never reaches it. What the answer reported may say the turn has to
        # compact now, while there is still room to compact in.
        self._track_growth(response)
        return self._step()

    def _closes_plan(self, text: str, tool_calls: list[dict[str, object]]) -> bool:
        """Whether a call that made tool calls is still the turn's answer: it
        wrote prose, its calls only updated or advanced plan tasks, and no task
        is left open — the plan instruction's close-with-the-answer. Read once
        those calls have run, so a call that failed never passes for a closed
        plan."""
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
        """Whether the exchange, at its end, is sent the plan nudge instead:
        its kind of turn plans (:func:`~abilities.plan.plans`); a step since
        its last nudge, if it had one, called a tool other than the plan —
        plan calls alone are not work; its plan has a task that is neither
        done nor cancelled — an exchange with no plan has nothing to finish;
        no subagent this turn spawned or messaged still has its answer to
        come, since that answer opens a turn of its own
        (:func:`~abilities.message_subagent.awaits_reply`); and the turn did
        not end on a message to its caller, since that subagent is waiting for
        the reply (:func:`~abilities.message_parent.ended_on_message_parent`)."""
        if not plans(self.config) or self._idle_since_nudge or self.uid is None:
            return False
        if all(task.status in _CLOSED_TASK for task in PlanTask.for_transcript(self.uid)):
            return False
        if awaits_reply(self.channel, self.turn_id):
            return False
        return not ended_on_message_parent(self.channel, self.turn_id)

    def _blocks_waiting(self) -> bool:
        """Whether a message already waits in the lane this execution blocks —
        the plan nudge must not be written over one: the turn ends for the
        waiting message instead, and it opens its own turn next
        (:meth:`drain`). A turn with a type blocks its own lane
        ``self.turn_id``; one with none — a subagent's or an outside agent's
        — works on a channel that is one lane, 0, per :func:`_lane_busy`."""
        lane = self.turn_id if self.config.type_value() is not None else 0
        return MessageQueue.oldest(self.channel, lane) is not None

    def _record_context_size(self, response: "ProviderResponse") -> None:
        """Keep what the answer this turn just took says of the thread's context,
        as the one number the thread stores and the surface renders: the answer's
        ``context_tokens`` over the window it was sent against, clamped to 1.0.

        Called from :meth:`_step` the moment a send returns, so it sees ONLY
        answers the turn kept — and every answer that came back of a send is kept
        now: the only one that never reaches here is a send the provider refused
        for length, which comes back as ``ContextLimit`` from
        :meth:`_send_fitting`. It runs before the step writes a row and before
        :meth:`_track_growth`, so the number pushed is the same reading the
        compaction checks act on, and the thread's row never lags the live turn.

        The window is the same pinned column :meth:`_track_growth` divides by —
        resolved on this turn's provider lane, never guessed at. A provider that
        reports no occupancy, or a lane with no window to divide by, gives no
        reading: nothing is written and nothing is pushed, so the stored value
        stays whatever the last kept answer left and the surface shows no ring. A
        processor whose config suppresses history has no thread carrying a
        conversation, so it neither writes nor pushes.

        Written to this exchange's own thread row — keyed ``(channel, turn_id)``,
        never by channel alone — then pushed as the ``context_size`` frame
        (:meth:`TurnSignal.context_size`), the frame being the only thing the
        number is worth sending: the payload reads come back off the row."""
        if self.config.suppress_history:
            return
        occupied = response.context_tokens
        if occupied is None:
            return
        # The window this answer was sent against — the same pinned column the
        # send resolved it from, not a guess at what the request weighed.
        window = self.provider_service.context_limit(self._provider_type())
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
        """The one place a turn decides to compact before its next step, holding
        both of the turn's own context rules.

        Called once a step is complete — its answer kept, its rows written, its
        calls run — and before the recursion into the next step, so a compaction
        here lands before the next send rather than after a refusal. It is reached
        ONLY from that recursion: a step that answered with no tool calls, or one
        that closed its plan, returns before it. So another step is certain to
        follow whenever this runs, and the answer that ENDS a turn never compacts
        anything here.

        The reading is the engine's own for the request in hand: the answer's
        ``context_tokens`` over the window that answer was sent against. Nothing
        is measured, estimated or tokenized, nothing is read from the database by
        channel, and nothing outlives the turn.

        Rule one — the occupancy point (:data:`_STEP_COMPACTION_AT`). A kept answer
        at or over that share of the window leaves the next send nowhere to go, so
        the history is compacted now. The answer itself is kept, stored and spoken
        either way: this point is not a limit the answer has to pass, it is a cue
        for what the NEXT request is built from. Nothing is discarded and nothing
        is raised out of a send for a merely-full window — only a provider refusal
        raises ``ContextLimit`` mid-send.

        Rule two — the growth check. The first kept answer of a turn has no growth.
        From the next, the growth ``Z`` is what one step added since the last, and
        ``window - occupied`` is the room left: room no greater than
        :data:`_GROWTH_MARGIN_STEPS` steps' worth of growth means the next send or
        the one after it runs out, so the history is compacted now — a turn growing
        5% of the window a step compacts at 90% used, one growing 15% at 70%. Tokens
        throughout, never fractions: those two boundaries are exact and float noise
        must not decide them. A turn that does not grow (the same cached prompt
        re-read with nothing added) is never compacted by THIS rule — the occupancy
        point, or the provider refusing the request, is what catches those. A
        one-shot turn has no history to compact and is not tracked at all.

        The compaction is the turn's own ladder (:meth:`_recover_context`) — the
        same one a provider refusal goes through, so a turn folds the same thing
        whichever way it noticed the wall: its own steps when there are steps to
        fold, the thread's history otherwise. The step's answer is kept either way — this decides
        nothing about what has already been said, only what the next send is built
        from — and afterwards the previous reading is forgotten, so the next step
        starts with no growth.
        """
        if self.config.suppress_history:
            return
        occupied = response.context_tokens
        if occupied is None:
            return
        # The window that answer was sent against: the same pinned column the send
        # resolved it from, on the same provider lane, not a guess at what the
        # request weighed.
        window = self.provider_service.context_limit(self._provider_type())
        if not window:
            return
        previous = self._context_occupied
        self._context_occupied = occupied
        # Rounded to the token so the float fraction cannot decide an exact
        # boundary: 0.9 of a 120,000-token window is 108,000, not 108,000.0000001.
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
            self._rebuild_after_compaction()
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
        self._rebuild_after_compaction()

    def _recover_context(self, limit: ContextLimit) -> None:
        """Make the next send fit. The ladder the turn owns — ``ContextLimit``
        only reports the wall, it never decides what to do about it.

        In this order, cheapest fold first:

        * A processor whose config suppresses history has NO recovery available
          and says so immediately instead of pretending:
          ``transcript_service.read()`` returns ``[]`` for it, so the thread
          compactor finds nothing to fold, writes no watermark, and the retry
          re-sends a byte-identical request. Letting the exception out on the
          first hit — rather than burning the ladder's three attempts on a
          request nothing has changed — is what keeps the failure honest. It also
          terminates the recursion the ladder would otherwise create: the turn
          compaction pass is itself such a processor, so an oversized fold would
          spawn another fold, each sub-processor starting a fresh
          ``_context_limit_hits``, and the bound would never bind.
        * This exchange has calls the last turn compaction left standing
          (:meth:`TurnCompactionService.foldable_calls`) — steps to fold — so
          fold the turn: a first-person summary of those steps into
          :attr:`turn_compaction`, held in memory only, and the thread's history
          is left exactly as it was. Calls the framework wrote for the turn —
          the turn-zero memory seed, the thread compactor's own marker — are not
          steps it took, so they are never what makes this rung fire.
        * Otherwise there is nothing of this turn's own left to fold — step 0,
          or a turn holding only its summary with no new calls since — so fold
          the thread: dispatch the thread compactor.

        Re-sending is deliberately NOT done here: the retry belongs to the step
        loop that owns the recursion, not to an exception. Both callers — the
        step loop after a refusal and the growth tracker before the next send —
        rebuild the conversation (:meth:`_rebuild_after_compaction`) and send
        again, under ``_CONTEXT_LIMIT_RECOVERY_LIMIT``.
        """
        if self.config.suppress_history:
            logger.warning(
                "[ContextLimit] %s tokens against a %s window on a suppressed-history "
                "channel (%s) — nothing to compact, letting it out",
                limit.measured or "?", limit.window or "?", self.channel,
            )
            raise limit
        logger.warning(
            "[ContextLimit] %s tokens against a %s window — compacting turn %s",
            limit.measured or "?", limit.window or "?", self.turn_id,
        )
        if TurnCompactionService.foldable_calls(self):
            TurnCompactionService.capture(self)
            return
        self._compact_thread()

    def _compact_thread(self) -> None:
        """Fold the thread's settled history: the thread compactor, on this
        turn's channel. It erases what it folds behind a watermark; what this
        turn was working on is either already folded into
        :attr:`turn_compaction` or has no steps to fold yet."""
        self.dispatch_service.dispatch(
            ThreadCompaction.NAME, {"act_summary": "Compacting conversation"},
        )

    def _rebuild_after_compaction(self) -> None:
        """Rebuild what a compaction rewrote: the conversation opens from the
        compacted history again (next :meth:`_build_messages` call), with the
        message's plan read back into the trail (:meth:`_read_plan_back`)."""
        self._conversation = []
        self._read_plan_back()

    def _send_fitting(self) -> "ProviderResponse":
        """Send this step's request, checking for a cancel before every attempt
        and again once the answer lands, before anything is stored. On
        ``ContextLimit`` — which is now only ever the provider refusing the request
        for length: an answer that merely reports a nearly-full window is kept, not
        turned into an exception — compact and send again;
        compaction is the only lever here, so a hit that survives it is not a
        retry — it is a request that cannot be made to fit (one oversized turn, a
        window smaller than the prompt itself) — and it is let out after
        ``_CONTEXT_LIMIT_RECOVERY_LIMIT`` attempts rather than spun on. A
        compaction rewrites the history the conversation opened with, so the
        next attempt builds it afresh (:meth:`_build_messages`), with the
        message's plan read back into it (:meth:`_read_plan_back`)."""
        while True:
            if self.turn_execution_service.should_stop():
                raise _TurnCancelled()
            try:
                response = self._send_with_retry(self._build_request())
            except ContextLimit as limit:
                self._context_limit_hits += 1
                if self._context_limit_hits > _CONTEXT_LIMIT_RECOVERY_LIMIT:
                    raise
                self._recover_context(limit)
                self._context_occupied = None
                self._rebuild_after_compaction()
                continue
            self._context_limit_hits = 0
            if self.turn_execution_service.should_stop():
                raise _TurnCancelled()
            return response

    def _settle(self, response: "ProviderResponse") -> bool:
        """Store the row of a call that made no tool calls and decide, in one
        ``BEGIN IMMEDIATE`` transaction shared with :meth:`deliver`,
        :meth:`drain` and cancel, whether it ends the turn. No person's
        message joins a working turn any more: the plan nudge is the only
        in-turn write, and it lands when the plan is still open
        (:meth:`_owes_nudge`) and no message already waits in a lane this
        turn blocks (:meth:`_blocks_waiting`) — the row is stored settled=0,
        the nudge is written into the turn after it, and the caller steps
        again. A message waiting in one of those lanes beats the nudge: the
        row is stored settled and the execution closes COMPLETED, and the
        waiting message opens its own turn next (:meth:`drain`). A call that
        answered while closing its plan was already stored and its calls run
        by :meth:`_step`, so its row is only stamped settled, under the same
        rule. Frames for these writes go out only after the commit; a cancel
        that landed first aborts before anything is written. Returns whether
        the turn is settled."""
        with self._atomic():
            if self.turn_execution_service.should_stop():
                raise _TurnCancelled()
            nudge = self._owes_nudge() and not self._blocks_waiting()
            if not response.tool_calls:
                formatted = self._store(response.text, settled=not nudge)
                self._capture_thinking_trace(response)
            else:
                formatted = self._format(response.text or "")
                if not nudge and not self.config.skip_transcript:
                    self.transcript_service.settle(cast("int", self.current_transcript_id))
            if nudge:
                self.transcript_service.append_input(_PLAN_NUDGE, joined=True)
                self._idle_since_nudge = True
            else:
                closed = self.turn_execution_service.finish(TurnExecution.COMPLETED)
                if closed is None and self.execution is not None:
                    # finish() logged and swallowed a failed write: roll the
                    # terminal row back with it so the crash path closes the
                    # turn, rather than commit a reply under a row still open.
                    raise RuntimeError("the turn's execution could not be closed")
        if nudge:
            self._consume_joined()
            return False
        self._result_text = formatted
        return True

    def _consume_joined(self) -> None:
        """Take in every message joined since the last boundary: file it under
        the assistant row the model just wrote, so the act trail shows it after
        that row's tool calls — the order the model sees it in — and tell it to
        the model in the same words, after that reply and its tool results."""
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
        """Activate, on a turn whose message is a delegate's late reply, the
        tools that reply needs (:func:`~abilities._delegate.replying_tools`):
        the delegate itself, so the turn can follow up without looking it up,
        and the tools its follow-up instruction names. A reply's row carries
        its delegate call's ``tool_calls`` id. Only a turn that is replied to
        late gets them — a subtask's or a delegate's own turn never does."""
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

    # ── provider send ──────────────────────────────────────────────────────────

    def _send_with_retry(self, request: ProviderRequest) -> ProviderResponse:
        """Send with the turn's resend budget: one attempt, then one retry per
        entry of ``_PROVIDER_RETRY_WAITS_S``, each held for the wait that entry
        names. ``ContextLimit`` reaches this layer only from the provider refusing
        an oversized payload — never from an answer's reported occupancy, which is
        nobody's reason to throw a served answer away — and it is re-raised
        untouched here, because resending an unchanged request just fails again, so
        the step loop compacts and continues instead; every other
        provider failure is retried, emitting the
        user-facing retry notice before each resend. A cancel or Stop observed in
        a failed call — or during a wait — ends the turn through
        ``_TurnCancelled`` rather than spending the rest of the ladder. Only a
        final retry that fails raises a clean, surfaceable
        ``ProviderRetriesExhaustedError``."""
        last_exc: Exception | None = None
        attempts = 1 + len(_PROVIDER_RETRY_WAITS_S)
        for attempt in range(1, attempts + 1):
            try:
                return self.provider_service.send(request)
            except ContextLimit:
                raise
            except Exception as exc:  # noqa: BLE001 — resend policy lives here, not in the provider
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
                logger.info(
                    "[MessageProcessor] resend %s/%s held for %ss", attempt + 1, attempts, wait,
                )
                self.provider_service.emit_retry(
                    attempt + 1, attempts,
                    "The AI provider had a problem — retrying…",
                )
                if self._hold_resend_pause(wait):
                    raise _TurnCancelled() from exc
        provider = last_exc.provider if isinstance(last_exc, ProviderResponseError) else ""
        raise ProviderRetriesExhaustedError(
            "The AI provider failed to respond after several attempts. Please try again in a moment.",
            provider=provider,
        ) from last_exc

    def _hold_resend_pause(self, seconds: float) -> bool:
        """Hold the pause before one resend for at most ``seconds``, and report
        whether the turn is to stop instead of waiting it out. No plain sleep:
        Stop and cancel are a DB flag read on another thread
        (:meth:`TurnExecutionService.should_stop`), and the provider's ``aborted``
        event is set only by the watcher of a call in flight, which no call is
        here. So the pause is held in :data:`_RETRY_STOP_POLL_S` slices with the
        stop flag re-read between them — a Stop arriving minutes into the
        512-second pause is seen within one slice, never after it."""
        deadline = time.monotonic() + seconds
        while True:
            if self.turn_execution_service.should_stop():
                return True
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return False
            # One poll slice, never the whole pause: this is what keeps a
            # minutes-long wait answerable to Stop.
            time.sleep(min(remaining, _RETRY_STOP_POLL_S))

    def _build_request(self) -> ProviderRequest:
        """Assemble this step's provider-neutral request off the prompt and tool
        services: the system prompt and conversation this execution
        opened with (:meth:`_build_messages`), and the tools offered now."""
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
            type=self._provider_type(),
            tools=tools or None,
            thinking_mode=level,
            cache_prefix=True,
        )

    def _provider_type(self) -> ProviderType:
        """Route to the vision/delegate/chat provider lane by config (precedence
        vision > delegate > chat)."""
        if self.config.uses_vision_provider:
            return ProviderType.VISION
        if self.config.uses_delegate_provider:
            return ProviderType.DELEGATE
        return ProviderType.CHAT

    def _build_messages(self) -> list[dict[str, object]]:
        """This execution's conversation. Its first send opens it with one user
        message: the assembled user prompt (history + tool-result re-feed live
        inside ``prompt_service``) wrapped by the compaction checkpoint, plus
        this turn's image when one is attached. Every later step only appends
        to it — each reply as received (:meth:`_append_reply`), its tool
        results (:meth:`_dispatch_tools`), and whatever the loop tells the
        model in between (:meth:`_append`)."""
        if not self._conversation:
            message: dict[str, object] = {
                "role": "user",
                "content": self.compaction_service.checkpoint(self.prompt_service.user_prompt()),
            }
            image = self.prompt_service.image()
            if image is not None:
                message["image"] = image
            self._conversation.append(message)
        return list(self._conversation)

    def _append_reply(self, response: "ProviderResponse", text: str) -> None:
        """Add a reply that said or called anything to the conversation:
        ``text`` and its tool calls for a provider of another family, and the
        message exactly as received for a request back to the one that sent
        it."""
        if not text.strip() and not response.tool_calls:
            return
        message: dict[str, object] = {"role": "assistant", "content": text}
        if response.tool_calls:
            message["tool_calls"] = response.tool_calls
        if response.native is not None:
            message["native"] = {"provider": response.provider, "message": response.native}
        self._conversation.append(message)

    def _append(self, content: str) -> None:
        """Tell the model ``content`` as the next user message of this
        execution's conversation."""
        self._conversation.append({"role": "user", "content": content})

    # ── transcript writes ──────────────────────────────────────────────────────

    def _store(self, text: str, *, settled: bool) -> str:
        """Format the model's prose for its channel and, unless the config skips
        the transcript, append it as this provider call's assistant row (which
        pokes open surfaces itself) — ``settled`` only for the turn's terminal
        call. The new row becomes the anchor for everything the call goes on
        to write. Returns the formatted text."""
        formatted = self._format(text or "")
        if self.config.skip_transcript:
            return formatted
        self.current_transcript_id = self.transcript_service.append_assistant(formatted, settled=settled)
        return formatted

    def _capture_thinking_trace(self, response: "ProviderResponse") -> None:
        """Persist one ``transcript_thinking`` row when the provider returned a
        non-empty ``thinking_block``. Skips entirely when ``skip_transcript`` is
        set (same gate as ``_store`` — those channels have no transcript anchor).
        The trace is captured after the cancel checkpoint and after this
        response's row is stored, so the anchor is fresh:
        ``current_transcript_id if set else uid`` — exactly the rule
        ``ToolCallService._transcript_id`` uses. A stored response anchors to
        its own row, same as its tool calls; a thinking-only empty completion
        stores no row and anchors to the turn's current anchor."""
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
        """Render markdown to HTML for channels whose reply is rendered as HTML
        (``RENDERS_HTML``); pass raw text through for every other channel.
        HTML branch is sanitized at the persist-time boundary so both the live
        WS send and the GET/refresh read paths inherit it."""
        if self.config.RENDERS_HTML:
            from services.markup import markdown_to_html, sanitize  # noqa: PLC0415
            return sanitize(markdown_to_html(text))
        return text or ""

    @staticmethod
    def _invocation_key(name: str, canonical: dict[str, object]) -> tuple[str, str]:
        """The guard's per-tool tally key: ``(name, canonical-params-json)``.

        Keyed on the CANONICAL (sanitised + key-healed) params dispatch will
        actually execute, not the raw provider args: a model cycling synonym
        keys (city/loc/place/region → location) would otherwise mint a fresh
        key each step while running byte-identical calls, evading the tally.
        ``canonical`` must therefore be the output of
        ``DispatchService.canonical_params`` — this is the sole key constructor,
        shared by the writer (``_guard_runaway``) and the reader
        (``DispatchService._repeat_call_steer`` via ``repeat_call_count``)."""
        return (name, json.dumps(canonical, sort_keys=True, default=str))

    def repeat_call_count(self, tool_name: str, canonical_params: dict[str, object]) -> int:
        """How many times this tool has been invoked with these exact canonical
        params this turn.

        Read by :meth:`~services.dispatch_service.DispatchService._repeat_call_steer`
        to steer the model from the second identical call. The count was tallied
        by :meth:`_guard_runaway` BEFORE dispatch, so a call that has not yet
        dispatched has not yet been counted. Dispatches bypassing ``_step``
        (compactor, document upload) have zero
        tally and never steer here."""
        return self._tool_invocations[self._invocation_key(tool_name, canonical_params)]

    def _guard_runaway(self, text: str, tool_calls: list[dict[str, object]]) -> None:
        """Trip a loud ``RunAwayLoop`` when this turn's step chain is repeating
        itself instead of converging — the backstop when no ``max_steps`` is set.

        Called on every tool-bearing (recursing) step BEFORE the calls are stored
        or dispatched, and NEVER on the terminal (no-tool) step, so a clean final
        answer that echoes earlier prose is not mistaken for a loop. Two
        independent tallies, both scoped to this turn_execution (this instance
        persists across the whole recursive ``_step`` chain, including inline
        post-compaction continuations): the same ``(tool, canonical params)``
        invoked ``_RUNAWAY_TOOL_CALL_LIMIT`` times, or the same non-empty response
        text emitted ``_RUNAWAY_TEXT_LIMIT`` times. The tool tally keys on the
        canonical params ``DispatchService`` will execute (sanitised + key-healed),
        so cycling synonym keys that heal to one identical call cannot evade it.
        ``_drive`` catches the raise and stamps the turn CRASHED (Rule 7)."""
        stripped = (text or "").strip()
        if stripped:
            self._text_emissions[stripped] += 1
            if self._text_emissions[stripped] >= _RUNAWAY_TEXT_LIMIT:
                raise RunAwayLoop(
                    f"turn {self.turn_id}: identical response text emitted "
                    f"{self._text_emissions[stripped]} times — the model is looping",
                )
        for call in tool_calls:
            name = cast("str", call["name"])
            canonical = self.dispatch_service.canonical_params(
                name, cast("dict[str, object]", call.get("input") or {}),
            )
            key = self._invocation_key(name, canonical)
            self._tool_invocations[key] += 1
            if self._tool_invocations[key] >= _RUNAWAY_TOOL_CALL_LIMIT:
                raise RunAwayLoop(
                    f"turn {self.turn_id}: tool {name!r} invoked with identical "
                    f"parameters {self._tool_invocations[key]} times — the model is looping",
                )

    def _dispatch_tools(self, tool_calls: list[dict[str, object]]) -> None:
        """Run each tool call in order, checking for a cancel before every one so
        a stop lands between tools rather than mid-turn, and add what the model
        is shown for each to the conversation under the call's id — every call
        a reply makes is answered, or the provider rejects the next request."""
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

    # ── turn end ───────────────────────────────────────────────────────────────

    def _post_turn(self, response_text: str) -> None:
        """Dispatch this config's post-turn handler (§4.2), keyed on its stable
        transcript ``role``. A user-role turn (``user`` or ``schedule``) first
        names its thread if it has no label yet, now that its first answer has
        settled. The voice-presynthesis handler additionally requires the
        genuine ``user`` channel: ScheduledConfig also carries ``role='user'``
        but writes to its own channel and does not pre-synthesise speech (it
        self-surfaces in its own thread and the scheduler dock, with no
        user-channel relay). Every handler
        is isolated — a failure is logged, never propagated, so post-turn work
        can never fail an otherwise-complete turn."""
        role = self.config.role
        try:
            if role == "user":
                self._maybe_fire_gist()
                if self.channel == Channel.USER:
                    self._voice_presynthesis()
            elif role == "external_agent":
                self._disclose_to_human(response_text)
        except Exception as exc:  # noqa: BLE001 — post-turn work must never fail the turn
            logger.warning("[post_turn] %s handler failed (isolated): %s", role, exc)

    def _offer_memory_step(self) -> None:
        """Offer this completed turn to the memory-step service, which owns
        the scope and role gates (a memory step never fires for its own
        settle). Called from ``_drive`` after ``finish`` — never from inside
        the step recursion — so the step starts only after the turn's final
        provider call has settled and its execution row is closed. Isolated:
        a failure is logged, never propagated."""
        try:
            from services.memory_step_service import MemoryStepService  # noqa: PLC0415
            MemoryStepService.instance().on_settle(self)
        except Exception as exc:  # noqa: BLE001 — the turn is already complete; log, never raise
            logger.warning("[MessageProcessor] memory step trigger failed (isolated): %s", exc)

    def _close_browser_tab(self) -> None:
        """Close the browser tab this turn opened, however the turn ended. The
        browser keys a run's tab by the run's input row; a turn that never
        browsed has none, and closing it is a no-op. Never raises: the turn is
        already terminal, so a failed close is logged."""
        if self.uid is None:
            return
        try:
            close_session(self.uid)
        except Exception:  # noqa: BLE001 — the turn is already terminal; log, never raise
            logger.exception("[MessageProcessor] %s turn %s: closing its browser tab failed", self.channel, self.turn_id)

    def _report_to_caller(self, answer: str) -> None:
        """Hand this turn's outcome — the model's raw final text, since the
        reply is the input of a turn on the caller's channel and input rows
        are raw text — to the channel that spawned this subagent, when that
        caller did not wait for it: it opens a turn there, or queues behind
        the one running (:meth:`deliver`). Every ending is offered —
        completed, stopped or crashed — and
        :func:`~abilities._delegate.reply_to_caller` settles whether it is
        sent. Never raises: the turn is already terminal, so a reply that
        fails is logged and dropped, and the caller gets nothing."""
        try:
            reply_to_caller(self.channel, self.turn_id, answer)
        except Exception:  # noqa: BLE001 — the turn is already terminal; log, never raise
            logger.exception("[MessageProcessor] %s turn %s: reply to its caller failed", self.channel, self.turn_id)

    def _voice_presynthesis(self) -> None:
        """Kick background speech pre-synthesis for the row this exchange just
        settled — its terminal row, the current anchor once :meth:`_settle` has
        stored it. Not the turn's settle0: in a reply that is still the opener's
        answer. Runs on a fire-and-forget daemon thread — the pipeline owns
        every gate and terminal state, and running it inline would hold the
        drive thread, and with it the memory-step offer and any caller waiting
        in :meth:`result`, for the length of a synthesis."""
        settle_id = self.current_transcript_id
        if settle_id is None:
            return
        from services.voice_transcript_service import VoiceTranscriptService  # noqa: PLC0415
        Thread(
            target=VoiceTranscriptService.instance().synthesize_settled,
            args=(settle_id,), daemon=True,
        ).start()

    def _disclose_to_human(self, response_text: str) -> None:
        """When an external-agent config opts into looping in the human,
        deliver a hidden-input message narrating the exchange to the chat as a
        fresh message, so it opens its own thread at once. A no-op for agents
        that do not."""
        config = cast("_ExternalAgentConfig", self.config)
        if not config._loop_in_human:
            return
        disclosure_input = (
            f"An external agent called '{config._agent_name}' just contacted you "
            f"about '{config._project}'. "
            f"Here's what they said:\n\n\"{self.raw_input}\"\n\n"
            f"You replied:\n\n\"{response_text}\"\n\n"
            "Let the user know about this exchange in your own words."
        )
        MessageProcessor.deliver(UserConfig({"hidden_input": True}), disclosure_input, role=self.config.role)

    # ── setup (on the drive thread, before the first send) ─────────────────────

    def _setup(self) -> None:
        """Pre-loop setup: work out the waiting reminder once, before the
        first prompt reads it — this thread's waiting subagents, less the one
        whose own message opened this turn
        (:func:`~abilities.message_parent.waiting_reminder`) — seed
        the always-available tools — and ``message_parent`` on the turn of a
        subagent the chat spawned, the one kind that holds it, which no config
        can tell — read the model and thinking level off the turn's thread,
        fold the thread when its stored context size says it is already at the
        wall, gate thinking on the ``user`` channel, and seed the turn-zero
        flashback + any attachments."""
        self.waiting_reminder = waiting_reminder(
            self.channel,
            self.history_turn_id,
            cast("int | None", self.metadata.get("tool_call_id")),
        )
        self.active_tools = list(self.config.always_available or [])
        if holds(self.agent):
            self.active_tools.append(MessageParentAbility.NAME)
        anchor = self.transcript_service.anchor_row()
        if anchor is not None:
            self._offer_replying_tools([anchor])
        self._read_thread_settings()
        self._preemptive_compaction()
        if self.channel == Channel.USER:
            self._run_thinking_gate()
        self._seed_turn_zero()

    def _preemptive_compaction(self) -> None:
        """Fold the thread before the model sees this exchange at all, when the
        thread row says it is already at the wall.

        What is weighed is the thread's stored ``context_size`` — the reading of
        the last response the thread kept (:meth:`_record_context_size`), the one
        size the thread keeps. Above :data:`_PREEMPTIVE_COMPACTION_AT` the first
        send of a fresh exchange is the one most likely to be refused, and the
        growth check that normally pre-empts a wall cannot fire yet: it needs an
        answer of this turn to have landed. So the thread is folded now — a fresh
        exchange has no steps of its own to fold, so it is the thread's settled
        history (:meth:`_compact_thread`) either way.

        The number is taken as stored, never re-derived and never rescaled to the
        window in force now: a provider swap between turns can make it stale, and
        that is accepted — the turn's own safe-window, growth and refusal ladder
        still catches anything it misses. No reading (a thread that has never
        kept an answer, or a provider that reports none) means nothing to weigh.
        A processor whose config suppresses history has no thread carrying a
        conversation. The stored value is left exactly as it was; this turn's
        next kept response overwrites it.

        Nothing needs rebuilding afterwards: the conversation is opened from the
        history on the first :meth:`_build_messages`, which has not run yet.
        """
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
        """Take this turn's model and thinking level from its thread row. A
        model that is unset or no longer configured falls back to the default,
        and the default is stored on the thread so the fallback sticks. A turn
        with no thread row (a channel that writes no transcript, such as a
        compaction or a turn compaction) runs on the model its caller passed, else
        the default, at its own level."""
        thread = ThreadRow.of(self.channel, self.turn_id)
        if thread is None:
            self.provider_id = cast("int | None", self.metadata.get("provider_id"))
            return
        self.provider_id = cast("int | None", ProviderCacheService.chat_provider(thread.provider_id).get("id"))
        if self.provider_id is not None and self.provider_id != thread.provider_id:
            ThreadRow.set_settings(self.channel, self.turn_id, self.provider_id, thread.thinking_level)
        level = thread.thinking_level
        self.thinking_override = level if level in ("medium", "high") else None

    def _run_thinking_gate(self) -> None:
        """Pick this turn's thinking level: an explicit override wins outright;
        otherwise classify the input, fold it into the deliberation EMA to pick a
        bucket, and persist the raw score. Any classifier failure falls back to
        ``low`` — thinking selection can never fail a turn."""
        if self.thinking_override:
            self.thinking_level = self.thinking_override
            return
        try:
            from services.deliberation_score_service import DeliberationScoreService  # noqa: PLC0415
            from services.deliberation_ema_service import DeliberationEmaService  # noqa: PLC0415
            scalar = DeliberationScoreService().classify(self.raw_input)
            if scalar is None:
                self.thinking_level = "low"
                return
            _, bucket = DeliberationEmaService().update_and_bucket(scalar)
            self.thinking_level = bucket
            self.transcript_service.set_deliberation_score(scalar)
        except Exception:  # noqa: BLE001 — thinking selection must never fail the turn
            logger.exception("[MessageProcessor] thinking gate failed — defaulting to low")
            self.thinking_level = "low"

    def _seed_turn_zero(self) -> None:
        """Fire the turn-0 memory recall (when the config opts in) and upload any
        attachments in parallel before the first send. The recall dispatches like a
        normal tool call — ``_auto`` marks it the framework seed (``caller='seed'``
        in ``handle_recall``); the recorded row grounds the model's first request
        and is turn-scoped, so it drops at the next turn. ``PromptService.act_trail``
        renders it as a ``[background_memory]`` block, not a tool-call row.

        ``seeding_turn_zero`` is raised for the duration: seed dispatches are
        recorded on the trail but never surface a live pill (§6.10 — the WS
        silence lives in ``ToolCallService._emit``)."""
        self.seeding_turn_zero = True
        try:
            if self.config.memory_seed:
                self.dispatch_service.dispatch(
                    "recall", {"query": self.raw_input, "_auto": True}
                )
            attachments = list(self._placed_attachments)
            if attachments:
                from concurrent.futures import ThreadPoolExecutor  # noqa: PLC0415
                with ThreadPoolExecutor(max_workers=min(len(attachments), 8)) as pool:
                    list(pool.map(self._seed_upload_attachment, attachments))
        finally:
            self.seeding_turn_zero = False

    def _read_plan_back(self) -> None:
        """After a compaction, read the message's plan as the model would. The
        prompt never shows the plan, and the compaction drops the calls that
        built it from the trail; this read lands after the compaction, so the
        rebuilt trail shows the plan as it stands. Dispatched like the turn-zero
        seed, under its flag: recorded on the trail, never a live pill."""
        if not plans(self.config) or self.uid is None or PlanTask.next_position(self.uid) == 1:
            return
        self.seeding_turn_zero = True
        try:
            self.dispatch_service.dispatch(PlanAbility.NAME, {Keys.action: "read"})
        finally:
            self.seeding_turn_zero = False

    @classmethod
    def place_uploads(cls, paths: list[str]) -> list[str]:
        """For each staged tmp path: copy it into uploads/, remove the tmp
        staging file, and return its path relative to the documents store.

        The caller runs this before the turn opens and links the returned
        paths to the input row inside the open's transaction by
        :meth:`_link_files` — so a client refetching on the ``working`` frame
        ``open()`` emits already sees the linked rows. Placement never runs
        inside a transaction: copying a file of arbitrary size must not hold
        ``BEGIN IMMEDIATE``'s write lock. Extraction and the MIME dispatch
        stay on the drive thread via ``_seed_upload_attachment`` — a
        per-image vision call would otherwise block the request for seconds.

        Sandbox-checked: only real paths inside ``TMP_PATH_PREFIX`` that
        exist on disk are accepted; everything else is refused with a warn.
        """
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
            # Copy succeeded (FileParserService.place copies the file, never moves it).
            # Remove the tmp staging file.
            try:
                os.unlink(real)
            except OSError:
                logger.warning("[MessageProcessor] staged attachment not cleaned up: %s", real)
            placed.append(os.path.relpath(saved_path, FileMapperService.get_documents_path()))
        return placed

    def _seed_upload_attachment(self, saved_path: str) -> None:
        """Index the previously-placed attachment and dispatch by MIME.

        The file is assumed to already live in the documents store and the
        transcript_files link row is already written (performed by
        :meth:`_link_files` inside the open's transaction, before the
        execution row opens). This method only extracts content and dispatches
        ``vision`` (images) or ``read`` (anything else) on the SAVED absolute
        path.

        Indexing is a derived search artifact, so no failure of it may take the
        turn down with it — the dispatch below still runs and surfaces the file
        loudly on the act trail. The catch is deliberately not narrowed to the
        ``ValueError`` extraction raises: ``index`` also opens and writes the
        file-index database, so it can raise ``sqlite3`` errors (a failing disk
        surfaced as ``OperationalError: disk I/O error``), and a narrower catch
        let those escape the pool, escape ``_seed_turn_zero`` and kill the whole
        turn — attaching an image was enough to lose everything the user typed
        with it. Logged with its traceback, never silent.
        """
        import mimetypes

        from services.file_parser_service import FileParserService

        try:
            FileParserService().index(saved_path)
        except Exception:  # noqa: BLE001 — indexing is derived; the turn outlives it
            logger.exception(
                "[MessageProcessor] indexing %s failed for turn-zero dispatch", saved_path,
            )

        mime = mimetypes.guess_type(saved_path)[0] or ""
        if mime.startswith("image/"):
            self.dispatch_service.dispatch("vision", {"image": saved_path, "instructions": "Describe this image"})
        else:
            self.dispatch_service.dispatch("read", {"source": saved_path})

    def _maybe_fire_gist(self) -> None:
        """Name this thread after its first answer: when the thread has no
        label stored yet, launch the label call in the background. Runs after
        every completed user or schedule turn, so a thread whose first label
        call failed, or whose first turn crashed, is named on its next
        completed run; once a label is stored this does nothing. A schedule's
        thread id is the schedule's id, so the label is the one the scheduler
        shows. Any failure is logged and never fails the turn."""
        try:
            if not self.gist_service.bulk_get(self.channel, [self.turn_id]):
                from services.thread_gist_message_processor import maybe_ingest_gist  # noqa: PLC0415
                maybe_ingest_gist(self.channel, self.turn_id, self.config.type_value())
        except Exception as exc:  # noqa: BLE001 — labeling is best-effort; never fail the turn
            logger.warning("[MessageProcessor] gist ingest skipped for turn %s: %s", self.turn_id, exc)
