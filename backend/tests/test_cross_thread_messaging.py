# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests: one thread of the person's chat messaging another.

``list_threads`` shows the chat the other conversations it is holding — every
non-archived thread, newest first, each as its ``thread_id`` and its topical
summary — and ``message_thread`` takes one message into one of them. That
second tool adds no queue of its own: the message goes through the same
``MessageProcessor.deliver`` every other agent sender uses, so it opens a turn
of its own on the target at once while that thread is idle, and otherwise waits
as one ``message_queue`` row named for the thread it came from until the turn
working there ends. The chain is what these tests pin: an earlier incident
delivered one thread's text into the wrong conversation, so only the message the
call carries may reach only the thread the call names — and that thread's model
must be told, in its own prompt, which thread it came from. A listing is the
entry point of the whole flow, so it is pinned too: an archived thread is never
offered to be messaged. The refusals are pinned with it — a call naming this
very thread, a number no thread holds, an archived thread, or a caller that is
no chat thread at all — each answered with its own stored error and delivering
provably nothing: no queue row on any thread, no turn opened on the target, the
refused text in nobody's prompt. And the row a message does write is read the way
both consumers read it: the interface through the thread endpoint's
``reply_from``, the model through the label its history gives the same row.

Every call is made exactly as a turn makes one — through the real
``DispatchService`` of a real, inertly-constructed ``MessageProcessor`` standing
in the sending thread, with the NAME constants — so the ``tool_calls`` row, the
transcript row its call is anchored to, and the id the delivery carries are all
the production ones. The only substitution is the LLM network boundary
(``services.provider_service.build_client``, the seam every turn-driving test
uses): a double that answers every call with a short reply, can hold a call open
so a thread stays working while it is messaged, and keeps the text of every
request it was sent. Every assertion is on stored rows — the call's own row, the
input rows, the execution rows, the waiting rows — on what a thread's model was
given, on what a production labelling function answers for a stored row, or on
what the thread and queue endpoints answer for them; never on how often anything
was called.
"""

import json
import re
import sqlite3
import threading
import time
from collections.abc import Iterator
from typing import cast

import pytest
from flask.testing import FlaskClient

import services.provider_service as provider_service
from abilities._ability import UNKNOWN_TOOL
from abilities._delegate import agent_config
from abilities.list_threads import ListThreadsAbility
from abilities.message_thread import RECEIVED, THREAD_MESSAGE, MessageThreadAbility
from abilities.message_thread import _ARCHIVED, _NOT_FOUND, _SELF
from abilities.subtask import speaker
from abilities.web_search import WebSearchAbility
from configs.channels.user import UserConfig
from configs.enums.param_key import Keys
from controllers.message_processor import MessageProcessor
from models.agent import Agent
from models.provider_response import ProviderResponse
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript
from services.database import Database
from services.provider_api import ProviderApiRequest

pytestmark = pytest.mark.unit

_CHANNEL = "user"
# A thread's public id IS its turn id, so three threads are three turn ids no
# other test of this database hands out.
_A = 9401
_B = 9402
_C = 9403
# Each thread's own first exchange, which is what its summary names.
_A_QUESTION = "what should I charge them for the garden work?"
_A_ANSWER = "About 480, materials included."
_A_SUMMARY = "garden quote"
_B_QUESTION = "draft the reply to the plumber"
_B_ANSWER = "Here is a draft for you to edit."
_B_SUMMARY = "plumber reply"
_C_QUESTION = "what is on for saturday"
_C_ANSWER = "Farmers' market in the morning."
_C_SUMMARY = "saturday plans"
# The message one thread sends into another, and the second sender's.
_MESSAGE = "bring the quote up to 480"
_OTHER_MESSAGE = "ask them for the earlier slot instead"
# What a thread is working on while another one messages it — its own question,
# never the one its first exchange asked, so its input rows stay tellable.
_BUSY_QUESTION = "check whether the parts order landed"
# A number no thread of this database holds, for the refusal of an unknown id.
_UNKNOWN_THREAD = 9499
# The subagent that is refused the tool: its own turn, and the task it was given.
_D = 9404
_SUBAGENT_PROMPT = "find the bridge news"
_TURN_THREAD_NAMES = ("thread-gist",)
_TURN_THREAD_PREFIXES = ("turn-", "memory-step-")
# What DispatchService._render wraps around every ability answer it stores.
_ENVELOPE = re.compile(r"\A\[(?P<name>\w+)\([^)\n]*\)\]\n(?P<body>.*)\n\[end:(?P=name)\]\Z", re.DOTALL)


# ── the provider double and the harness around it ────────────────────────────


def _texts_of(value: object) -> list[str]:
    """Every piece of text one part of a request carries, in order: a string
    itself, the strings held inside content blocks or a mapping. The text of a
    request is what a thread's model was actually given, whatever shape the
    provider-neutral request happens to hold it in."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, dict):
        return [text for item in value.values() for text in _texts_of(item)]
    if isinstance(value, (list, tuple)):
        return [text for item in value for text in _texts_of(item)]
    return []


def _names_of(value: object) -> set[str]:
    """Every ``name`` a request's tool schemas carry, whatever the provider
    shape nests them in."""
    if isinstance(value, dict):
        own = {value["name"]} if isinstance(value.get("name"), str) else set()
        return own.union(*(_names_of(item) for item in value.values()))
    if isinstance(value, (list, tuple)):
        return set().union(*(_names_of(item) for item in value))
    return set()


class _Gate:
    """One held provider call: ``entered`` is set once the call is parked,
    and the call answers only once ``release`` is set."""

    def __init__(self) -> None:
        self.entered = threading.Event()
        self.release = threading.Event()


class _Provider:
    """Answers every call with a short text reply, and keeps the text of every
    request it was sent so a test can read what a thread's model was given.
    Each ``hold_next`` gate is taken by the next call to arrive, in order, and
    parks it until released — the window in which a thread stays working while
    it is messaged. Every reply ends its turn in one step, so the next gated
    call to arrive is the next turn's."""

    _REPLY = ProviderResponse(text="Noted.", model="scripted", tool_calls=None)

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._waiting: list[_Gate] = []
        self._made: list[_Gate] = []
        self._texts: list[str] = []
        self._tools: list[set[str]] = []

    def hold_next(self) -> _Gate:
        gate = _Gate()
        with self._lock:
            self._waiting.append(gate)
            self._made.append(gate)
        return gate

    def release_all(self) -> None:
        with self._lock:
            self._waiting.clear()
            made = list(self._made)
        for gate in made:
            gate.release.set()

    def get_context_limit(self) -> int:
        return 200000

    def request_texts(self) -> list[str]:
        """The system prompt and each message content of every request, in the
        order the calls went out."""
        with self._lock:
            return list(self._texts)

    def offered_with(self, text: str) -> set[str]:
        """The tool names offered by the request whose text holds ``text``."""
        with self._lock:
            offered = [tools for sent, tools in zip(self._texts, self._tools, strict=True) if text in sent]
        assert len(offered) == 1, f"{len(offered)} requests carried {text!r}"
        return offered[0]

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        parts = _texts_of(dto.system) + [text for message in dto.messages for text in _texts_of(message)]
        with self._lock:
            self._texts.append("\n".join(parts))
            self._tools.append(_names_of(dto.tools))
            gate = self._waiting.pop(0) if self._waiting else None
        if gate is not None:
            gate.entered.set()
            assert gate.release.wait(30), "the held provider call was never released"
        return self._REPLY


def _turn_threads() -> list[threading.Thread]:
    return [
        t for t in threading.enumerate()
        if t.name in _TURN_THREAD_NAMES or t.name.startswith(_TURN_THREAD_PREFIXES)
    ]


def _settle(timeout_s: float = 60.0) -> None:
    """Join every thread a turn spawns — the drive threads, including each one
    a turn's end opens for a waiting message, and their post-turn daemons — so
    the chat has fully settled and nothing leaks into the next test."""
    deadline = time.monotonic() + timeout_s
    while (pending := _turn_threads()) and time.monotonic() < deadline:
        for t in pending:
            t.join(timeout=max(0.0, deadline - time.monotonic()))
    leftover = [t.name for t in _turn_threads()]
    assert not leftover, f"turn threads never finished: {leftover}"


@pytest.fixture
def provider(chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch) -> Iterator[_Provider]:
    double = _Provider()
    monkeypatch.setattr(provider_service, "build_client", lambda *_a, **_k: double)
    yield double
    double.release_all()  # a failed test must not strand a parked drive thread
    _settle()


# ── a thread standing inertly, dispatching exactly as its turn does ──────────


def _exchange(turn_id: int, question: str, answer: str) -> MessageProcessor:
    """A real, settled user+assistant exchange in thread ``turn_id``, written
    through the production transcript writes. The processor is left standing in
    that thread with its transcript anchor set, which is what lets a tool call
    made from it be anchored and stamped exactly as a turn's would be."""
    mp = MessageProcessor(UserConfig(), turn_id, question)  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    mp.transcript_service.append_assistant(answer, settled=True)
    return mp


def _call_of(turn_id: int, tool_name: str, channel: str = _CHANNEL) -> ToolCall:
    """The one ``tool_name`` call stored for the turn ``turn_id`` of ``channel``
    — read back through the production join, so its id, state and result are as
    stored."""
    calls = [call for call in ToolCall.by_turn(channel, turn_id) if call.tool_name == tool_name]
    assert len(calls) == 1, f"thread {turn_id} has {len(calls)} {tool_name} calls stored"
    return calls[0]


def _dispatch(mp: MessageProcessor, tool_name: str, params: dict[str, object]) -> ToolCall:
    """Run one tool the way the ACT loop runs it — the real ``DispatchService``
    of the processor standing in the sending thread, which binds the ability,
    runs it and records its call — and return the row it stored, read back on
    the channel that processor runs on."""
    mp.dispatch_service.dispatch(tool_name, params)
    return _call_of(mp.turn_id, tool_name, mp.channel)


# ── reading what was stored ──────────────────────────────────────────────────


def _result_of(call: ToolCall, tool_name: str) -> str:
    """The body the call stored, unwrapped from the envelope
    ``DispatchService._render`` writes around every ability answer."""
    match = _ENVELOPE.match(call.result)
    assert match is not None, f"{tool_name} result is not a rendered envelope: {call.result!r}"
    assert match.group("name") == tool_name
    return match.group("body")


def _listing_of(call: ToolCall) -> object:
    """What a thread's ``list_threads`` call answered, parsed back out of the
    result it stored."""
    return json.loads(_result_of(call, ListThreadsAbility.NAME))


def _message_calls(turn_id: int) -> list[tuple[int, str, str]]:
    """Every ``message_thread`` call a thread made as ``(id, state, result)``,
    oldest first — each answered with its own target, never another's."""
    return [
        (cast("int", call.id), call.state, _result_of(call, MessageThreadAbility.NAME))
        for call in ToolCall.by_turn(_CHANNEL, turn_id)
        if call.tool_name == MessageThreadAbility.NAME
    ]


def _thread_rows(db: sqlite3.Connection) -> list[tuple[int, str | None, int]]:
    """The user-channel threads as ``(thread_id, summary, archived)``, newest
    first — the rows a listing is made of, an archived one included."""
    rows = db.execute(
        "SELECT turn_id, summary, archived FROM threads WHERE channel = ? ORDER BY turn_id DESC", (_CHANNEL,),
    ).fetchall()
    return [(int(r["turn_id"]), cast("str | None", r["summary"]), int(r["archived"])) for r in rows]


def _waiting_rows(db: sqlite3.Connection, thread_id: int) -> list[tuple[str, str, int, int | None]]:
    """The messages waiting on thread ``thread_id`` as ``(message, role,
    thread_id, tool_call_id)``, in the order they arrived."""
    rows = db.execute(
        "SELECT message, role, thread_id, tool_call_id FROM message_queue "
        "WHERE channel = ? AND thread_id = ? ORDER BY id",
        (_CHANNEL, thread_id),
    ).fetchall()
    return [
        (str(r["message"]), str(r["role"]), int(r["thread_id"]), cast("int | None", r["tool_call_id"]))
        for r in rows
    ]


def _thread_inputs(db: sqlite3.Connection, turn_id: int) -> list[tuple[str, str | None]]:
    """What thread ``turn_id`` was given as its own, as ``(content,
    tool_call_id)``, in the order the rows were written."""
    rows = db.execute(
        "SELECT content, tool_call_id FROM transcript WHERE channel = ? AND turn_id = ? AND role = 'user' ORDER BY id",
        (_CHANNEL, turn_id),
    ).fetchall()
    return [(str(r["content"]), cast("str | None", r["tool_call_id"])) for r in rows]


def _thread_executions(db: sqlite3.Connection, turn_id: int) -> list[tuple[str | None, str | None, str]]:
    """The executions opened on thread ``turn_id`` as ``(input text, input
    tool_call_id, state)``, in the order they opened."""
    rows = db.execute(
        "SELECT t.content, t.tool_call_id, e.state FROM turn_executions e "
        "LEFT JOIN transcript t ON t.id = e.input_id WHERE e.channel = ? AND e.turn_id = ? ORDER BY e.id",
        (_CHANNEL, turn_id),
    ).fetchall()
    return [
        (cast("str | None", r["content"]), cast("str | None", r["tool_call_id"]), str(r["state"]))
        for r in rows
    ]


def _start_busy_thread(provider: _Provider, turn_id: int, question: str) -> _Gate:
    """Thread ``turn_id`` is working on its own turn already: the person's
    message opens it on that thread, and its provider call is parked."""
    gate = provider.hold_next()
    MessageProcessor.process(UserConfig(), raw_input=question, turn_id=turn_id)
    assert gate.entered.wait(30), f"thread {turn_id}'s turn never reached its provider call"
    return gate


# ── 1. the listing a thread is given ─────────────────────────────────────────


def test_list_threads_answers_a_thread_with_every_live_thread_newest_first(db: sqlite3.Connection) -> None:
    """Every entry is a thread's ``thread_id`` and its summary, a thread nothing
    has named is offered with a null summary, and an archived thread is not
    offered at all."""
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)  # left unnamed on purpose
    _exchange(_C, _C_QUESTION, _C_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _C, _C_SUMMARY)
    Thread.set_archived(_CHANNEL, _C, True)
    assert _thread_rows(db) == [(_C, _C_SUMMARY, 1), (_B, None, 0), (_A, _A_SUMMARY, 0)]

    listing = _listing_of(_dispatch(a, ListThreadsAbility.NAME, {}))

    assert listing == [
        {"thread_id": _B, "summary": None},
        {"thread_id": _A, "summary": _A_SUMMARY},
    ]


# ── 2. a message into an idle thread ─────────────────────────────────────────


def test_messaging_an_idle_thread_gives_it_only_that_message(
    db: sqlite3.Connection, provider: _Provider
) -> None:
    """Thread A sends thread B one message: A is told it was received, and B
    opens a turn of its own whose input row is exactly that message, linked to
    this call's id, with nothing left waiting. B's model is given the message as
    coming from thread A — and A's own conversation is not handed to it."""
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)
    opened = provider.hold_next()  # B's turn, opened by the message, parks here

    call = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _MESSAGE})

    assert opened.entered.wait(30), "the thread messaged never opened a turn of its own"
    assert call.state == ToolCall.DONE
    assert _result_of(call, MessageThreadAbility.NAME) == (
        "Thread plumber reply has received your message and will notify you if needs be. "
        "Do not expect a response unless you asked for it. You will be invoked again if the thread messages you"
    )
    assert _thread_executions(db, _B) == [(_MESSAGE, str(call.id), "working")]
    assert _waiting_rows(db, _B) == []
    assert _thread_inputs(db, _B) == [(_B_QUESTION, None), (_MESSAGE, str(call.id))]
    assert _thread_executions(db, _A) == [], "the sending thread was given a turn of its own"

    addressed = THREAD_MESSAGE.format(thread=_A_SUMMARY, thread_id=_A, message=_MESSAGE)
    # B reads who sent it, and holds the tool it answers with.
    assert MessageThreadAbility.NAME in provider.offered_with(addressed)

    opened.release.set()
    _settle()

    assert _thread_executions(db, _B) == [(_MESSAGE, str(call.id), "completed")]
    assert _waiting_rows(db, _B) == []


# ── 3. a message into a busy thread ──────────────────────────────────────────


def test_messaging_a_busy_thread_waits_as_one_row_named_for_its_sender(
    db: sqlite3.Connection, provider: _Provider
) -> None:
    """Thread B is mid-turn when A messages it: A is told exactly what an idle
    thread would have told it, and the message waits as one row carrying B as
    its thread, A as its sender and this call's id. It becomes B's next turn —
    carrying only that message — when B's turn ends. B has no summary yet, so
    A is told its ``#thread_id``."""
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)  # left unnamed on purpose
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    working = _start_busy_thread(provider, _B, _BUSY_QUESTION)

    call = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _MESSAGE})

    assert call.state == ToolCall.DONE
    assert _result_of(call, MessageThreadAbility.NAME) == RECEIVED.format(thread=f"#{_B}")
    assert _waiting_rows(db, _B) == [(_MESSAGE, f"thread:{_A}", _B, cast("int", call.id))]
    assert _thread_executions(db, _B) == [(_BUSY_QUESTION, None, "working")]

    working.release.set()
    _settle()

    assert _waiting_rows(db, _B) == []
    assert _thread_executions(db, _B) == [
        (_BUSY_QUESTION, None, "completed"),
        (_MESSAGE, str(call.id), "completed"),
    ]
    assert _thread_inputs(db, _B) == [
        (_B_QUESTION, None), (_BUSY_QUESTION, None), (_MESSAGE, str(call.id)),
    ]


# ── 4. two threads messaging the same busy thread ────────────────────────────


def test_two_threads_messaging_one_busy_thread_wait_as_two_rows_each_theirs(
    db: sqlite3.Connection, provider: _Provider
) -> None:
    """A and C each message the working thread B: nothing is merged or lost —
    two waiting rows, the per-sender role keeping who sent which, each carrying
    its own call's id — and each sender was told only which thread took what it
    sent. Both become B's, in the order they arrived."""
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    c = _exchange(_C, _C_QUESTION, _C_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)
    working = _start_busy_thread(provider, _B, _BUSY_QUESTION)

    from_a = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _MESSAGE})
    from_c = _dispatch(c, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _OTHER_MESSAGE})

    assert _result_of(from_a, MessageThreadAbility.NAME) == RECEIVED.format(thread=_B_SUMMARY)
    assert _result_of(from_c, MessageThreadAbility.NAME) == RECEIVED.format(thread=_B_SUMMARY)
    assert _waiting_rows(db, _B) == [
        (_MESSAGE, f"thread:{_A}", _B, cast("int", from_a.id)),
        (_OTHER_MESSAGE, f"thread:{_C}", _B, cast("int", from_c.id)),
    ]
    assert _message_calls(_A) == [(cast("int", from_a.id), ToolCall.DONE, RECEIVED.format(thread=_B_SUMMARY))]
    assert _message_calls(_C) == [(cast("int", from_c.id), ToolCall.DONE, RECEIVED.format(thread=_B_SUMMARY))]

    working.release.set()
    _settle()

    assert _waiting_rows(db, _B) == []
    assert _thread_executions(db, _B) == [
        (_BUSY_QUESTION, None, "completed"),
        (_MESSAGE, str(from_a.id), "completed"),
        (_OTHER_MESSAGE, str(from_c.id), "completed"),
    ]


# ── 5. the refusals, each of which delivers nothing ──────────────────────────


def _subagent_turn(prompt: str, turn_id: int) -> MessageProcessor:
    """A subagent of the chat, standing inertly on its own channel exactly as a
    turn of its own presents: an ``agents`` row and its input row anchored, so
    a tool call made from it is anchored and stamped as its turn's would be."""
    with Database.transaction():
        agent = Agent(
            type=WebSearchAbility.NAME, prompt=prompt, spawned_by_channel=_CHANNEL,
            spawned_in_turn=_A, turn_id=turn_id, context_id=None,
        ).insert()
    mp = MessageProcessor(agent_config(agent), turn_id, prompt)  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    return mp


def _queue_rows(db: sqlite3.Connection) -> list[tuple[str, str, int]]:
    """Every message waiting on ANY thread of ANY channel, as ``(channel,
    message, thread_id)`` — a refusal leaves this empty."""
    rows = db.execute("SELECT channel, message, thread_id FROM message_queue ORDER BY id").fetchall()
    return [(str(r["channel"]), str(r["message"]), int(r["thread_id"])) for r in rows]


def _nothing_delivered(db: sqlite3.Connection, target: int) -> None:
    """The refusal reached nothing: no turn was ever opened on ``target``, no
    message waits on it, and none waits anywhere else either."""
    assert _thread_executions(db, target) == [], f"a refusal opened a turn on thread {target}"
    assert _waiting_rows(db, target) == [], f"a refusal left a message waiting on thread {target}"
    assert _queue_rows(db) == [], "a refusal queued a message"


def _reaches_no_prompt(provider: _Provider) -> None:
    """The refused text reached no conversation's prompt — no thread anywhere
    was invoked with it."""
    assert not any(_MESSAGE in text for text in provider.request_texts())


def test_a_thread_messaging_itself_is_refused_and_delivers_nothing(
    db: sqlite3.Connection, provider: _Provider
) -> None:
    """The calling thread's own id is refused, with the instruction to take
    another from the listing: the call's stored row carries exactly that, and
    the thread is given no message, no turn and nothing waiting."""
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)

    call = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _A, Keys.message: _MESSAGE})

    assert call.state == ToolCall.ERROR
    assert _result_of(call, MessageThreadAbility.NAME) == _SELF.format(
        thread_id=_A, list_threads=ListThreadsAbility.NAME,
    )
    _nothing_delivered(db, _A)
    _nothing_delivered(db, _B)
    assert _thread_inputs(db, _A) == [(_A_QUESTION, None)]
    assert _thread_inputs(db, _B) == [(_B_QUESTION, None)]
    _reaches_no_prompt(provider)


def test_an_id_no_thread_holds_is_refused_and_opens_no_thread(db: sqlite3.Connection, provider: _Provider) -> None:
    """A number the listing never handed out is refused with the pointer back to
    the listing. It is refused before anything is written: ``deliver`` would have
    opened a turn on that number, reachable by no thread and no person."""
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)

    call = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _UNKNOWN_THREAD, Keys.message: _MESSAGE})

    assert call.state == ToolCall.ERROR
    assert _result_of(call, MessageThreadAbility.NAME) == _NOT_FOUND.format(
        thread_id=_UNKNOWN_THREAD, list_threads=ListThreadsAbility.NAME,
    )
    _nothing_delivered(db, _UNKNOWN_THREAD)
    _nothing_delivered(db, _B)
    assert _thread_inputs(db, _UNKNOWN_THREAD) == []
    assert db.execute(
        "SELECT COUNT(*) FROM threads WHERE channel = ? AND turn_id = ?", (_CHANNEL, _UNKNOWN_THREAD),
    ).fetchone()[0] == 0, "the unknown id was given a thread of its own"
    assert _thread_inputs(db, _B) == [(_B_QUESTION, None)]
    _reaches_no_prompt(provider)


def test_an_archived_thread_refuses_the_message_and_takes_no_turn(
    db: sqlite3.Connection, provider: _Provider
) -> None:
    """A thread the person archived answers nothing: the refusal names it by its
    label and says how it would be restored, and the archived thread stays
    exactly as it was — no message written, no turn opened, nothing waiting."""
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)
    assert Thread.set_archived(_CHANNEL, _B, True)
    assert _thread_rows(db)[0][0] == _B  # still the newest thread, just archived

    call = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _MESSAGE})

    assert call.state == ToolCall.ERROR
    assert _result_of(call, MessageThreadAbility.NAME) == _ARCHIVED.format(thread=_B_SUMMARY)
    _nothing_delivered(db, _B)
    assert _thread_inputs(db, _B) == [(_B_QUESTION, None)]
    assert [t for t in _thread_rows(db) if t[0] == _B] == [(_B, _B_SUMMARY, 1)], "the archive was undone"
    _reaches_no_prompt(provider)


def test_a_subagent_taking_the_tool_is_refused_as_an_unknown_tool(
    db: sqlite3.Connection, provider: _Provider
) -> None:
    """Only a thread of the person's own chat addresses another of its threads:
    a turn on a subagent's channel gets the unknown-tool refusal, and the chat
    thread it named is left untouched — no message, no queue row, no turn."""
    _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)
    worker = _subagent_turn(_SUBAGENT_PROMPT, _D)
    assert worker.channel != _CHANNEL

    call = _dispatch(worker, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _MESSAGE})

    assert call.state == ToolCall.ERROR
    assert _result_of(call, MessageThreadAbility.NAME) == UNKNOWN_TOOL.format(
        tool_name=MessageThreadAbility.NAME,
    )
    _nothing_delivered(db, _B)
    assert _thread_inputs(db, _B) == [(_B_QUESTION, None)]
    _reaches_no_prompt(provider)


# ── 6. how the row a thread wrote is labelled, for both readers ──────────────

_EXPECTED_REPLY_FROM = {"tool_name": MessageThreadAbility.NAME, "summary": _A_SUMMARY, "kind": "thread"}
"""What both readers of the row get for a message one thread sent another: the
tool it came through, the sending thread's label, and that it is a thread's."""


def _turn_messages(client: FlaskClient, turn_id: int) -> list[dict[str, object]]:
    """The messages of one thread's block as the interface reads them — through
    the Flask app and the production serializer, not a call into it."""
    resp = client.get(f"/api/threads/{turn_id}", query_string={"type": "user"})
    assert resp.status_code == 200
    block = cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])
    return cast("list[dict[str, object]]", block["messages"])


def _queued_messages(client: FlaskClient) -> list[dict[str, object]]:
    """Every message the queue endpoint says is waiting on the person's channel."""
    resp = client.get("/api/threads/queue", query_string={"type": "user"})
    assert resp.status_code == 200
    queue = cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])
    return cast("list[dict[str, object]]", queue["messages"])


def test_the_row_a_thread_wrote_is_labelled_for_the_person_and_the_model(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], db: sqlite3.Connection, provider: _Provider
) -> None:
    """A's message sits in idle B as one row, and both readers of that row name
    where it came from: the interface is handed ``reply_from`` carrying the
    sending thread and no speaker label of its own (the collapsed pill is the
    frontend's to word), and the history the model is given labels the same
    stored row by its sending thread and the id a reply goes back to."""
    client, _client_db, _store = authed_client
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)
    opened = provider.hold_next()  # B's turn, opened by the message, parks here

    call = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _MESSAGE})

    assert opened.entered.wait(30), "the thread messaged never opened a turn of its own"
    opened.release.set()
    _settle()

    rows = [m for m in _turn_messages(client, _B) if m["content"] == _MESSAGE]
    assert len(rows) == 1, "the message is not the one row it was"
    message = rows[0]
    assert message["role"] == "user"
    assert message["reply_from"] == _EXPECTED_REPLY_FROM
    assert message.get("speaker") is None, "the interface was given the model's label"

    stored = Transcript.get(int(cast("str", message["id"])))
    assert stored is not None
    assert stored.tool_call_id == str(call.id)
    assert speaker(stored) == f"Message from thread {_A_SUMMARY} (thread_id {_A})"
    assert _thread_inputs(db, _B) == [(_B_QUESTION, None), (_MESSAGE, str(call.id))]


def test_a_waiting_thread_message_is_listed_with_its_sending_thread(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], db: sqlite3.Connection, provider: _Provider
) -> None:
    """B is working when A messages it, so the message is still waiting: the
    queue endpoint lists that one row against B carrying the same ``reply_from``
    a stored row would, which is how the person sees which of their own threads
    it came from before the message is ever opened."""
    client, _client_db, _store = authed_client
    a = _exchange(_A, _A_QUESTION, _A_ANSWER)
    _exchange(_B, _B_QUESTION, _B_ANSWER)
    Thread.set_summary(_CHANNEL, _A, _A_SUMMARY)
    Thread.set_summary(_CHANNEL, _B, _B_SUMMARY)
    working = _start_busy_thread(provider, _B, _BUSY_QUESTION)

    call = _dispatch(a, MessageThreadAbility.NAME, {Keys.thread_id: _B, Keys.message: _MESSAGE})

    assert _waiting_rows(db, _B) == [(_MESSAGE, f"thread:{_A}", _B, cast("int", call.id))]
    queued = _queued_messages(client)
    assert [(m["message"], m["thread_id"]) for m in queued] == [(_MESSAGE, _B)]
    assert queued[0]["reply_from"] == _EXPECTED_REPLY_FROM

    working.release.set()
    _settle()

    assert _queued_messages(client) == []
    assert _thread_inputs(db, _B) == [
        (_B_QUESTION, None), (_BUSY_QUESTION, None), (_MESSAGE, str(call.id)),
    ]
