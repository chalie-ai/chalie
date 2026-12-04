"""Feature test: an outside agent's calls take turns, and each waits for its answer.

An outside agent talks to Chalie through ``talk_to_chalie`` and gets the turn's
answer as the call's result. A call made while another works opens no turn
until that one ends; calls made meanwhile merge into one waiting message and
share one answer; a message a restart left waiting is kept at login and opened
by the agent's next call; the memory step after the agent's turn never holds
its next call back; and the turn that tells the person about a looped-in
exchange opens a thread of its own beside the person's working turn.

Drives the real production entry points (the external agents' MCP tool and a
chat turn, each through ``MessageProcessor``) against the real, fully-migrated
SQLite DB. The only substitution is the LLM network boundary
(``services.provider_service.build_client``).
"""

import asyncio
import sqlite3
import threading
import time
from typing import cast

import pytest
from mcp.types import CallToolResult, TextContent

from configs.channels.external_agent import EAMPConfig
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from mcp_server.server import create_mcp_server
from services.message_queue_service import MessageQueueService
from tests._delegates import (
    USER,
    WAIT_S,
    ChannelProvider,
    Held,
    assistant_texts,
    drain,
    patched,
    text,
    wait,
)

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

_AGENT = "atlas-reviewer"
_PROJECT = "lighthouse-migration"
_AGENT_CHANNEL = f"external-agent:{_AGENT}"


def _talk(message: str, *, loop_in_human: bool = False) -> list[str]:
    """What the outside agent :data:`_AGENT` gets back from one
    ``talk_to_chalie`` call about :data:`_PROJECT`."""
    result = asyncio.run(create_mcp_server().call_tool("talk_to_chalie", {
        "message": message, "agent_name": _AGENT, "project_or_task_name": _PROJECT,
        "loop_in_human": loop_in_human,
    }))
    assert isinstance(result, CallToolResult) and not result.is_error
    return [block.text for block in result.content if isinstance(block, TextContent)]


def _executions(db: sqlite3.Connection, channel: str) -> int:
    """How many turns ever opened on *channel*."""
    return cast("int", db.execute(
        "SELECT COUNT(*) FROM turn_executions WHERE channel = ?", (channel,),
    ).fetchone()[0])


# ── an outside agent's calls take turns ──────────────────────────────────────


def _talk_apart(message: str) -> tuple[threading.Thread, list[str]]:
    """One ``talk_to_chalie`` call made on a thread of its own, so a test can
    make another while it waits: the thread, and what the call gets back
    (filled in once it returns)."""
    got: list[str] = []
    thread = threading.Thread(target=lambda: got.extend(_talk(message)), name="outside-agent-call")
    thread.start()
    return thread, got


def _waiting_for(db: sqlite3.Connection, said: str) -> str:
    """The message the outside agent's channel holds once it holds *said*."""
    deadline = time.monotonic() + WAIT_S
    while time.monotonic() < deadline:
        rows = db.execute("SELECT message FROM message_queue WHERE channel = ?", (_AGENT_CHANNEL,)).fetchall()
        if rows and said in rows[0]["message"]:
            assert len(rows) == 1
            return cast("str", rows[0]["message"])
        time.sleep(0.02)
    raise AssertionError(f"nothing holding {said!r} waited on the agent's channel in {WAIT_S:.0f}s")


def _agent_turns(db: sqlite3.Connection) -> list[str]:
    """The input text of every turn the outside agent's channel opened, oldest first."""
    rows = db.execute(
        "SELECT t.content FROM turn_executions e JOIN transcript t ON t.id = e.input_id "
        "WHERE e.channel = ? AND t.role = ? ORDER BY e.id",
        (_AGENT_CHANNEL, EAMPConfig(agent_name=_AGENT, project=_PROJECT, loop_in_human=False).role),
    ).fetchall()
    return [str(r["content"]) for r in rows]


def test_a_second_call_from_an_outside_agent_waits_for_the_first_and_gets_its_own_answer(
    db: sqlite3.Connection,
) -> None:
    """The outside agent asks again while its first call is still being
    answered. The second call opens no turn while the first works; once the
    first turn ends, the second call's own message opens its turn, and the
    call returns that turn's answer — not the first call's."""
    first_turn = Held(text("First answer."))
    provider = ChannelProvider(chat=[first_turn, text("Second answer.")])

    with patched(provider):
        first, first_got = _talk_apart("first question")
        wait(first_turn.entered, "the first call's turn to reach the provider")
        second, second_got = _talk_apart("second question")
        _waiting_for(db, "second question")

        assert _agent_turns(db) == ["first question"]
        assert second_got == []

        first_turn.gate.set()
        first.join(WAIT_S)
        second.join(WAIT_S)
        drain()

    assert provider.unused() == {}
    assert (first_got, second_got) == (["First answer."], ["Second answer."])
    [opened_first, opened_second] = _agent_turns(db)
    assert "first question" in opened_first and "second question" not in opened_first
    assert "second question" in opened_second and "first question" not in opened_second


def test_calls_made_while_one_works_merge_into_one_waiting_message_and_share_one_answer(
    db: sqlite3.Connection,
) -> None:
    """Two more calls arrive while the outside agent's first call works. They
    merge into one waiting message, so one turn opens for both once the first
    ends: its input holds both texts, and both callers get that turn's
    answer."""
    first_turn = Held(text("First answer."))
    provider = ChannelProvider(chat=[first_turn, text("Merged answer.")])

    with patched(provider):
        first, first_got = _talk_apart("first question")
        wait(first_turn.entered, "the first call's turn to reach the provider")
        second, second_got = _talk_apart("second question")
        _waiting_for(db, "second question")
        third, third_got = _talk_apart("third question")
        merged = _waiting_for(db, "third question")

        assert "second question" in merged
        first_turn.gate.set()
        for caller in (first, second, third):
            caller.join(WAIT_S)
        drain()

    assert provider.unused() == {}
    assert (first_got, second_got, third_got) == (["First answer."], ["Merged answer."], ["Merged answer."])
    [_, opened] = _agent_turns(db)
    assert "second question" in opened and "third question" in opened


def test_a_leftover_outside_agent_message_stays_queued_at_login_and_the_next_call_opens_it_at_once(
    db: sqlite3.Connection,
) -> None:
    """The outside agent's caller died in a restart, leaving its message
    waiting with nobody to return an answer to. The drain at login keeps it, since
    no config opens it without a caller. The agent's next call joins it and,
    with no turn working, opens the turn at once: that turn's input holds both
    texts, and nothing is left queued."""
    left = "a question whose caller is gone"
    role = EAMPConfig(agent_name=_AGENT, project=_PROJECT, loop_in_human=False).role
    MessageQueueService.enqueue(_AGENT_CHANNEL, role, 0, left)
    provider = ChannelProvider(chat=[text("Fresh answer.")])

    with patched(provider):
        assert MessageProcessor.drain(_AGENT_CHANNEL) is None
        assert db.execute("SELECT COUNT(*) FROM message_queue").fetchone()[0] == 1
        assert _agent_turns(db) == []

        call, answered = _talk_apart("a question from a live caller")
        call.join(Held._GATE_TIMEOUT_S / 2)
        assert answered == ["Fresh answer."]
        drain()

    assert provider.unused() == {}
    [opened] = _agent_turns(db)
    assert left in opened and "a question from a live caller" in opened
    assert db.execute("SELECT COUNT(*) FROM message_queue").fetchone()[0] == 0


def test_the_memory_step_after_an_outside_agents_turn_does_not_hold_its_next_call_back(
    db: sqlite3.Connection, real_memory_step: None,
) -> None:
    """The memory step that follows a turn runs on the outside agent's own
    channel while the agent asks again. It is not the agent's call, so the
    next call opens its turn at once and is answered while the memory step is
    still working."""
    memory = Held(text("nothing new"))
    provider = ChannelProvider(chat=[text("First answer."), text("Second answer.")], background=[memory])

    with patched(provider):
        assert _talk("first question") == ["First answer."]
        wait(memory.entered, "the memory step to reach the provider")
        second, second_got = _talk_apart("second question")
        second.join(Held._GATE_TIMEOUT_S / 2)
        assert second_got == ["Second answer."]
        memory.gate.set()
        drain()

    assert provider.unused() == {}
    assert len(_agent_turns(db)) == 2


def _told_turns(db: sqlite3.Connection) -> list[sqlite3.Row]:
    """The user-channel turns that tell the person something — the ones with
    no input row of their own — once one has completed."""
    deadline = time.monotonic() + WAIT_S
    while time.monotonic() < deadline:
        rows = db.execute(
            "SELECT turn_id FROM turn_executions WHERE channel = ? AND input_id IS NULL AND state = 'completed'",
            (USER,),
        ).fetchall()
        if rows:
            return cast("list[sqlite3.Row]", rows)
        time.sleep(0.02)
    raise AssertionError(f"no turn telling the person something completed in {WAIT_S:.0f}s")


def test_a_loop_in_disclosure_opens_its_own_thread_beside_the_persons_working_turn(
    db: sqlite3.Connection,
) -> None:
    """The person's chat is answering when an outside agent that loops the
    person in gets its own answer. The turn that tells the person about the
    exchange is a new thread, so it never waits on the person's: it opens at
    once beside it — with no input row of its own, as a turn that tells the
    person something always has — and its answer lands in a thread of its
    own. Nothing is left waiting."""
    asked = "what is the capital of France"
    persons_turn = Held(text("Your answer."))
    provider = ChannelProvider(chat=[persons_turn, text("Paris."), text("Told the person.")])

    with patched(provider):
        person = MessageProcessor.deliver(UserConfig(), "plan my week", role="user")
        assert person is not None
        wait(persons_turn.entered, "the person's turn to reach the provider")
        answered = _talk(asked, loop_in_human=True)
        assert answered == ["Paris."]
        [told] = _told_turns(db)
        assert db.execute("SELECT COUNT(*) FROM message_queue").fetchone()[0] == 0
        assert _executions(db, USER) == 2

        persons_turn.gate.set()
        person.result()
        drain()

    assert provider.unused() == {}
    assert told["turn_id"] != person.turn_id
    assert assistant_texts(db, USER, told["turn_id"]) == ["Told the person."]
    assert assistant_texts(db, USER, person.turn_id) == ["Your answer."]
    assert asked in [r for r in provider.requests if r.route == "chat"][-1].text
    assert db.execute("SELECT COUNT(*) FROM message_queue").fetchone()[0] == 0
