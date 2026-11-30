"""Feature tests: what the message queue guarantees between senders.

Every message an agent sends to a thread of the person's chat — or to another
agent — is a run of its own; it never joins the one working.
``MessageProcessor.deliver`` opens it at once on an idle lane and otherwise
queues it, one waiting row per sender (``role``) per lane — lane X is thread X,
and a message to no thread starts a new one, so it never waits: the same
sender's next message is appended to its waiting row, different senders wait as separate rows. Every turn's end
(``_drive``'s last step) and login open the oldest waiting row through
``MessageProcessor.drain``, one per turn end. The person's own sends — merging,
identical repeats, replies, files, stopping — are covered by
``test_turn_join.py``; these tests cover the senders that are agents. They
drive the real ``MessageProcessor`` ACT loop, the real ``transcript`` /
``turn_executions`` / ``message_queue`` tables and the real transactions
against the real migrated SQLite database.

The only substitution is the LLM network boundary
(``services.provider_service.build_client``, the seam every turn-driving test
uses): a double that answers every call with a short reply and can hold a call
open, so a turn stays working while messages are delivered. Every assertion is
on stored rows — input rows, execution rows, waiting rows — never on how often
anything was called.
"""

import sqlite3
import threading
import time
from collections.abc import Iterator
from typing import cast

import pytest

import services.provider_service as provider_service
from abilities._delegate import agent_config
from abilities.web_search import WebSearchAbility
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from exceptions import AgentStopped
from models.agent import Agent
from models.message_queue import MessageQueue
from models.provider_response import ProviderResponse
from services.database import Database
from services.provider_api import ProviderApiRequest
from tests.helpers import NO_PLAN, is_planning_request

pytestmark = pytest.mark.unit

_CHANNEL = "user"
# A channel no config declares, so no turn can open a message waiting on it.
_UNOPENED_CHANNEL = "no-such-channel"
_BUSY_QUESTION = "plan my week"
# Two subagents, as the ``role`` their messages to the chat carry.
_SEARCH = "delegate:web_search:1"
_BROWSE = "delegate:web_browse:2"
_TURN_THREAD_NAMES = ("skill-suggest", "thread-gist")
_TURN_THREAD_PREFIXES = ("turn-", "memory-step-")


# ── the provider double and the harness around it ────────────────────────────


class _Gate:
    """One held provider call: ``entered`` is set once the call is parked,
    and the call answers only once ``release`` is set."""

    def __init__(self) -> None:
        self.entered = threading.Event()
        self.release = threading.Event()


class _Provider:
    """Answers every call with a short text reply. Each ``hold_next`` gate is
    taken by the next call to arrive, in order, and parks it until released —
    the window in which a test delivers messages to a chat whose turn is
    working. A turn's planning pre-pass is answered at once with no plan and
    takes no gate, so every gated call is a turn's single step and the next one
    to arrive is the next turn's."""

    _REPLY = ProviderResponse(text="Noted.", model="scripted", tool_calls=None)

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._waiting: list[_Gate] = []
        self._made: list[_Gate] = []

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

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        if is_planning_request(dto):
            return NO_PLAN
        with self._lock:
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


def _start_busy_chat(provider: _Provider) -> tuple[MessageProcessor, _Gate]:
    """The person asks the chat something and the turn is still working on it:
    its provider call is parked."""
    gate = provider.hold_next()
    chat = MessageProcessor.process(UserConfig(), raw_input=_BUSY_QUESTION)
    assert gate.entered.wait(30), "the chat's turn never reached its provider call"
    return chat, gate


# ── reading what was stored ──────────────────────────────────────────────────


def _queued(db: sqlite3.Connection, channel: str = _CHANNEL) -> list[tuple[str, int | None]]:
    """The messages waiting on ``channel`` as ``(message, tool_call_id)``, in
    the order they arrived."""
    rows = db.execute(
        "SELECT message, tool_call_id FROM message_queue WHERE channel = ? ORDER BY id", (channel,),
    ).fetchall()
    return [(str(r["message"]), cast("int | None", r["tool_call_id"])) for r in rows]


def _senders(db: sqlite3.Connection, channel: str = _CHANNEL) -> list[str]:
    """Who each message waiting on ``channel`` is from, in arrival order."""
    rows = db.execute("SELECT role FROM message_queue WHERE channel = ? ORDER BY id", (channel,)).fetchall()
    return [str(r["role"]) for r in rows]


def _input_row(db: sqlite3.Connection, row_id: int | None) -> tuple[str, str | None]:
    """The input row ``row_id`` as ``(content, tool_call_id)``."""
    row = db.execute("SELECT content, tool_call_id FROM transcript WHERE id = ?", (row_id,)).fetchone()
    assert row is not None, f"no input row {row_id}"
    return str(row["content"]), cast("str | None", row["tool_call_id"])


def _inputs(db: sqlite3.Connection) -> list[tuple[int, int, str, str | None]]:
    """The chat's input rows as ``(id, turn_id, content, tool_call_id)``, in
    the order they were written."""
    rows = db.execute(
        "SELECT id, turn_id, content, tool_call_id FROM transcript "
        "WHERE channel = ? AND role = 'user' ORDER BY id",
        (_CHANNEL,),
    ).fetchall()
    return [
        (int(r["id"]), int(r["turn_id"]), str(r["content"]), cast("str | None", r["tool_call_id"]))
        for r in rows
    ]


def _executions(db: sqlite3.Connection) -> list[tuple[int, str | None, str | None, str]]:
    """The chat's executions as ``(turn_id, input text, input tool_call_id,
    state)``, in the order they opened."""
    rows = db.execute(
        "SELECT e.turn_id, t.content, t.tool_call_id, e.state FROM turn_executions e "
        "LEFT JOIN transcript t ON t.id = e.input_id WHERE e.channel = ? ORDER BY e.id",
        (_CHANNEL,),
    ).fetchall()
    return [
        (
            int(r["turn_id"]),
            cast("str | None", r["content"]),
            cast("str | None", r["tool_call_id"]),
            str(r["state"]),
        )
        for r in rows
    ]


def _open_inputs(db: sqlite3.Connection) -> list[int | None]:
    """The input row of every execution still working on the chat."""
    rows = db.execute(
        "SELECT input_id FROM turn_executions WHERE channel = ? AND ended_at IS NULL ORDER BY id", (_CHANNEL,),
    ).fetchall()
    return [cast("int | None", r["input_id"]) for r in rows]




# ── 1. an idle chat ──────────────────────────────────────────────────────────


def test_a_message_delivered_to_an_idle_chat_opens_its_own_turn_before_deliver_returns(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """Nothing is working on the chat and nothing waits, so an agent's message
    opens its turn at once: by the time ``deliver`` returns, the message is the
    chat's input row — carrying the tool call that sent it — and the turn's
    execution is open on that row. Nothing was queued, and the turn runs to
    completion."""
    gate = provider.hold_next()

    opened = MessageProcessor.deliver(UserConfig(), "x", role=_SEARCH, tool_call_id=7)

    assert opened is not None
    assert _input_row(db, opened.uid) == ("x", "7")
    assert _open_inputs(db) == [opened.uid]
    assert _queued(db) == []

    assert gate.entered.wait(30), "the opened turn never reached its provider call"
    gate.release.set()
    _settle()
    assert _executions(db) == [(opened.turn_id, "x", "7", "completed")]


# ── 2. a busy chat: one waiting row per sender, one turn per turn end ────────


def test_two_senders_messages_wait_as_two_rows_and_the_chats_end_opens_only_the_oldest(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """The person's question is still being answered when two agents report
    back. Neither message joins the working turn and neither opens a second
    one: each waits as a row of its own, in arrival order. When the question's
    turn ends, exactly one new turn opens — the FIRST sender's, carrying its
    own tool call — and the second sender's message is still waiting behind
    it."""
    chat, first = _start_busy_chat(provider)

    assert MessageProcessor.deliver(
        UserConfig(), "the search finished", role=_SEARCH, thread_id=chat.turn_id, tool_call_id=11,
    ) is None
    assert MessageProcessor.deliver(
        UserConfig(), "the browse finished", role=_BROWSE, thread_id=chat.turn_id, tool_call_id=12,
    ) is None
    assert _queued(db) == [("the search finished", 11), ("the browse finished", 12)]
    assert _senders(db) == [_SEARCH, _BROWSE]
    assert _open_inputs(db) == [chat.uid]

    second = provider.hold_next()
    first.release.set()
    assert second.entered.wait(30), "the question's turn end opened no waiting message"

    assert [(text, call, state) for _, text, call, state in _executions(db)] == [
        (_BUSY_QUESTION, None, "completed"),
        ("the search finished", "11", "working"),
    ]
    assert _queued(db) == [("the browse finished", 12)]
    assert _senders(db) == [_BROWSE]
    second.release.set()


def test_two_senders_waiting_messages_become_two_consecutive_turns_in_arrival_order(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """Two senders' messages wait behind the person's question. Once
    everything has settled, each became a turn of its own, after the question
    and in the order it arrived; every turn completed, nothing was lost or
    answered twice, and nothing is left waiting."""
    chat, gate = _start_busy_chat(provider)
    assert MessageProcessor.deliver(
        UserConfig(), "the search finished", role=_SEARCH, thread_id=chat.turn_id, tool_call_id=21,
    ) is None
    assert MessageProcessor.deliver(
        UserConfig(), "the browse finished", role=_BROWSE, thread_id=chat.turn_id, tool_call_id=22,
    ) is None

    gate.release.set()
    _settle()

    inputs = _inputs(db)
    assert [text for _, _, text, _ in inputs] == [_BUSY_QUESTION, "the search finished", "the browse finished"]
    assert {turn_id for _, turn_id, _, _ in inputs} == {chat.turn_id}, "every message lands in the thread it was sent to"
    assert [(text, call, state) for _, text, call, state in _executions(db)] == [
        (_BUSY_QUESTION, None, "completed"),
        ("the search finished", "21", "completed"),
        ("the browse finished", "22", "completed"),
    ]
    assert _queued(db) == []


# ── 3. one sender's waiting messages merge ───────────────────────────────────


def test_one_senders_replies_while_the_chat_works_merge_into_one_row_and_one_turn(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """A subagent reports back twice while the person's question is still
    being answered. Its second message is appended to the row already waiting
    — one row, ``\\n\\n``-separated — taking over the newer tool call, and an
    identical repeat of it changes nothing. Another sender's message stays a
    row of its own. When the question's turn ends the
    merged row opens ONE turn carrying both messages and the newer tool call,
    and the other sender's opens the next."""
    chat, gate = _start_busy_chat(provider)
    thread = chat.turn_id

    for text, role, call in (
        ("found the bridge news", _SEARCH, 41), ("the browse finished", _BROWSE, 43),
        ("and the tram news", _SEARCH, 42), ("and the tram news", _SEARCH, 44),
    ):
        assert MessageProcessor.deliver(UserConfig(), text, role=role, thread_id=thread, tool_call_id=call) is None

    assert _senders(db) == [_SEARCH, _BROWSE]
    merged = MessageQueue.waiting(_CHANNEL, _SEARCH, thread)
    assert merged is not None
    assert (merged.message, merged.tool_call_id) == ("found the bridge news\n\nand the tram news", 42)

    gate.release.set()
    _settle()

    assert [(text, call, state) for _, text, call, state in _executions(db)] == [
        (_BUSY_QUESTION, None, "completed"),
        ("found the bridge news\n\nand the tram news", "42", "completed"),
        ("the browse finished", "43", "completed"),
    ]
    assert _queued(db) == []


# ── 4. a stopped subagent takes nothing and drops what waits ─────────────────


@pytest.mark.parametrize("ending", [Agent.CANCELLED, Agent.FAILED])
def test_a_subagent_that_ended_cancelled_or_failed_drops_its_waiting_messages_and_takes_no_more(
    db: sqlite3.Connection, ending: str,
) -> None:
    """Messages wait on a subagent's own channel from two senders. Once the
    subagent ended cancelled or failed it can open no turn again: the next
    drain deletes every message waiting for it — and only for it, the chat's
    stay — and opens nothing; a message delivered to it afterwards is refused
    rather than queued."""
    with Database.transaction():
        agent = Agent(
            type=WebSearchAbility.NAME, prompt="find the bridge news", spawned_by_channel=_CHANNEL,
            spawned_in_turn=1, turn_id=1, context_id=None,
        ).insert()
        MessageQueue(channel=agent.channel, role=_CHANNEL, thread_id=0, message="any news?", tool_call_id=51).save()
        MessageQueue(channel=agent.channel, role=_BROWSE, thread_id=0, message="one more thing", tool_call_id=None).save()
        MessageQueue(channel=_CHANNEL, role=_SEARCH, thread_id=0, message="for the chat", tool_call_id=52).save()
    assert len(_queued(db, agent.channel)) == 2
    if ending == Agent.CANCELLED:
        assert Agent.cancel(agent.agent_id)
    else:
        assert Agent.end(agent.agent_id, agent.turn_id, Agent.FAILED, None)

    assert MessageProcessor.drain(agent.channel) is None

    assert _queued(db, agent.channel) == []
    assert _queued(db) == [("for the chat", 52)]
    with pytest.raises(AgentStopped):
        MessageProcessor.deliver(agent_config(agent), "still there?", role=_CHANNEL, tool_call_id=53)
    assert _queued(db, agent.channel) == []
    assert db.execute("SELECT COUNT(*) FROM turn_executions WHERE channel = ?", (agent.channel,)).fetchone()[0] == 0


# ── 5. the drain at login ────────────────────────────────────────────────────


def test_at_login_a_message_left_waiting_opens_and_a_drain_while_the_chat_works_opens_nothing(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """A restart cut off the turn a message was waiting behind, so no turn end
    is left to open it. The drain at login opens it on the now-idle chat and removes
    it from the queue. A message waiting on a channel the queue cannot open
    stays where it is, and the drain carries on rather than failing. While
    the reopened turn works, a further drain opens nothing — a second message
    keeps waiting — and that turn's own end opens it."""
    MessageQueue(channel=_CHANNEL, role=_SEARCH, thread_id=0, message="left waiting before the restart", tool_call_id=31).save()
    MessageQueue(channel=_UNOPENED_CHANNEL, role=_SEARCH, thread_id=0, message="a reminder", tool_call_id=None).save()
    gate = provider.hold_next()

    opened = {channel: MessageProcessor.drain(channel) for channel in MessageQueue.channels()}

    chat_turn = opened[_CHANNEL]
    assert chat_turn is not None
    assert _input_row(db, chat_turn.uid) == ("left waiting before the restart", "31")
    assert _open_inputs(db) == [chat_turn.uid]
    assert _queued(db) == []
    assert opened[_UNOPENED_CHANNEL] is None
    assert _queued(db, _UNOPENED_CHANNEL) == [("a reminder", None)]

    assert MessageProcessor.deliver(
        UserConfig(), "a second message", role=_BROWSE, thread_id=chat_turn.turn_id, tool_call_id=32,
    ) is None
    assert MessageProcessor.drain(_CHANNEL) is None
    assert _open_inputs(db) == [chat_turn.uid]
    assert _queued(db) == [("a second message", 32)]

    assert gate.entered.wait(30), "the reopened turn never reached its provider call"
    gate.release.set()
    _settle()
    assert [text for _, text, _, _ in _executions(db)] == ["left waiting before the restart", "a second message"]
    assert _queued(db) == []


# ── 6. delivering while a turn ends ──────────────────────────────────────────


_SENDERS = 4
# Bounds the run should the chat's end ever be slow to observe.
_MAX_REPORTS_PER_SENDER = 25


def test_messages_delivered_as_the_chats_turn_ends_are_each_answered_exactly_once_one_turn_at_a_time(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """Several agents report back at the very moment the person's question is
    answered, and keep reporting while its turn closes. Whichever side of the
    turn's end each message lands on — opened at once on an idle chat, or
    queued (merged with its sender's earlier waiting messages) and opened by a
    later turn's end — once everything settles every message was answered
    exactly once, inside one run of one sender's, carrying that sender's
    newest tool call; one agent's messages were answered in the order it sent
    them; no two runs of the thread ever ran at once (no run's rows interleave
    with another's); and nothing is left waiting."""
    chat, gate = _start_busy_chat(provider)
    start = threading.Barrier(_SENDERS + 1)
    chat_ended = threading.Event()
    lock = threading.Lock()
    sent: list[tuple[int, str, int, int | None]] = []
    errors: list[BaseException] = []

    def send_from(sender: int) -> None:
        """Report from the moment the question's turn is released until one
        report has gone out after that turn's end, so the reports straddle it."""
        try:
            start.wait(30)
            for k in range(_MAX_REPORTS_PER_SENDER):
                after_the_end = chat_ended.is_set()
                text, call_id = f"agent {sender} report {k}", 100 * (sender + 1) + k
                opened = MessageProcessor.deliver(
                    UserConfig(), text, role=f"delegate:web_search:{sender + 1}",
                    thread_id=chat.turn_id, tool_call_id=call_id,
                )
                with lock:
                    sent.append((sender, text, call_id, None if opened is None else opened.uid))
                if after_the_end:
                    return
        except BaseException as exc:  # noqa: BLE001 — surfaced by the assertion below
            with lock:
                errors.append(exc)

    senders = [threading.Thread(target=send_from, args=(n,), name=f"agent-{n}") for n in range(_SENDERS)]
    for t in senders:
        t.start()
    try:
        start.wait(30)
        gate.release.set()
        chat.result()
        chat_ended.set()
    finally:
        chat_ended.set()
        for t in senders:
            t.join(30)
    _settle(timeout_s=120)

    assert errors == []
    inputs = _inputs(db)
    # Every report sits in exactly one input row: a row holds one sender's
    # reports, ``\n\n``-separated in the order that sender sent them.
    pieces = [(row_id, turn_id, piece, call) for row_id, turn_id, text, call in inputs[1:] for piece in text.split("\n\n")]
    assert sorted(piece for _, _, piece, _ in pieces) == sorted(text for _, text, _, _ in sent)
    assert inputs[0][2] == _BUSY_QUESTION
    where = {piece: (row_id, turn_id, call) for row_id, turn_id, piece, call in pieces}
    call_of = {text: call_id for _, text, call_id, _ in sent}
    for row_id in {row_id for row_id, _, _, _ in pieces}:
        in_row = [piece for r, _, piece, _ in pieces if r == row_id]
        owners = {piece.split(" report ")[0] for piece in in_row}
        assert len(owners) == 1, f"one turn mixed senders: {in_row}"
        assert where[in_row[-1]][2] == str(call_of[in_row[-1]]), f"{in_row} lost its newest tool call"
    for _, text, _, opened_uid in sent:
        if opened_uid is not None:
            assert where[text][0] == opened_uid, f"the turn opened for {text!r} carries another message"
    assert {turn_id for _, turn_id, _, _ in inputs} == {chat.turn_id}, "a message left the thread it was sent to"
    for sender in range(_SENDERS):
        own = [(where[text][0], k) for k, (n, text, _, _) in enumerate(sent) if n == sender]
        assert own == sorted(own), f"agent {sender}'s reports were answered out of order: {own}"

    roles = [str(r["role"]) for r in db.execute(
        "SELECT role FROM transcript WHERE channel = ? AND role IN ('user', 'assistant') ORDER BY id", (_CHANNEL,),
    ).fetchall()]
    assert roles == ["user", "assistant"] * len(inputs), f"two runs of the thread ran at once: {roles}"
    assert {state for _, _, _, state in _executions(db)} == {"completed"}
    assert len(_executions(db)) == len(inputs)
    assert _queued(db) == []


def test_a_message_delivered_while_one_waits_on_an_idle_chat_opens_a_turn_at_once(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """A restart left a message waiting on a chat that works on nothing, so no
    turn end is coming to open it. The next message from the same sender joins
    it and opens the turn at once rather than queueing behind it: the turn's
    input holds both texts and nothing is left queued."""
    MessageQueue(channel=_CHANNEL, role=_SEARCH, thread_id=0, message="left waiting before the restart", tool_call_id=None).save()

    assert MessageProcessor.deliver(UserConfig(), "and one more", role=_SEARCH) is None
    _settle()

    assert _queued(db) == []
    [(_, _, content, _)] = _inputs(db)
    assert "left waiting before the restart" in content and "and one more" in content
