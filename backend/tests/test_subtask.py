"""Feature test: a subtask runs beside the person's chat and always answers
it; a scheduled task waits for its subtask instead.

A ``subtask`` call from the chat opens a background turn on the subtask's own
``delegate:subtask:<agent_id>`` channel and returns at once, so the chat keeps
working.
Whatever way the subtask ends, its outcome comes back on the chat as an input
row linked to the call that asked for it ("Reply from subtask #N"):

* it opens a user turn of its own: at once when the caller has finished, or,
  while the caller still works, queued until the caller's turn ends;
* a scheduled task's subtask is waited for: its answer is the call's result
  and nothing is sent back afterwards;
* a subtask cannot start one of its own;
* a subtask stopped by its caller's stop sends nothing back — no one is
  waiting — while one stopped on its own sends a notice that it was cancelled,
  and one that crashed or that a restart cut off sends a notice that it
  crashed;
* the memory step runs on the subtask's own channel too, in a turn of its own, and
  that turn has no caller: it sends nothing back, finished or cut off.

Drives the real production entry point (construct inertly, ``begin()``,
``result()``) against the real, fully-migrated SQLite DB: the real
``SubtaskAbility``, ``DispatchService``, ``TurnExecutionService``, boot-time
sweep and reply, and Flask thread reads all run. The only substitution is the
LLM network boundary (``services.provider_service.build_client``), served by
the shared :class:`tests._delegates.ChannelProvider`; a turn whose order
matters is pinned by holding its provider call on a ``threading.Event``.
"""

import logging
import sqlite3
from typing import cast

import pytest
from flask.testing import FlaskClient

from configs.channels import config_for
from configs.channels.scheduled import ScheduledConfig
from configs.channels.subtask import UserSubtaskConfig
from configs.channels.user import UserConfig
from configs.enums.channels import Channel
from configs.enums.config_type import ConfigTypeEnum
from controllers.message_processor import _MAX_PROVIDER_ATTEMPTS, MessageProcessor
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from run import _reply_to_swept_delegates
from services.agent_service import CANCELLED_TEXT, CRASHED_TEXT
from services.memory_step_service import memory_step_config
from services.turn_execution_service import TurnExecutionService
from tests._delegates import (
    WAIT_S,
    ChannelProvider,
    Entry,
    Held,
    agent_number,
    as_sent,
    begin,
    block,
    calls,
    calls_of,
    child,
    chip,
    dies,
    drain,
    execution,
    listening,
    messages,
    patched,
    process_deaths_expected,
    raises,
    replies,
    text,
    tool,
    wait,
)

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider", "earlier_agents")]

_SUBTASK = Channel.DELEGATE_SUBTASK.value
_USER = Channel.USER.value
_SCHEDULE = Channel.SCHEDULE.value
_TASK = "list the primes below 6"
_ANSWER = "2, 3, 5"
_EXHAUSTED = "The AI provider failed to respond after several attempts. Please try again in a moment."

_START = calls(tool("subtask", action="start", instructions=_TASK))


def _all_replies(db: sqlite3.Connection) -> list[str]:
    """The content of every reply row any subtask sent to the user's
    conversation, oldest first."""
    return [
        cast("str", r["content"]) for r in db.execute(
            "SELECT content FROM transcript WHERE channel = ? AND role = 'user' AND tool_call_id IS NOT NULL "
            "ORDER BY id",
            (_USER,),
        ).fetchall()
    ]


def _memory_turns(db: sqlite3.Connection, channel: str) -> list[int]:
    """Every memory-step turn on a subtask's own *channel* — the turns whose
    opening row carries the ``memory`` role."""
    return [
        cast("int", r["turn_id"]) for r in db.execute(
            "SELECT DISTINCT turn_id FROM transcript WHERE channel = ? AND role = 'memory' ORDER BY turn_id",
            (channel,),
        ).fetchall()
    ]


def _errors(caplog: pytest.LogCaptureFixture, logger: str) -> list[str]:
    """Every ERROR record *logger* emitted during the test."""
    return [r.getMessage() for r in caplog.records if r.name == logger and r.levelno >= logging.ERROR]


def _first_call(db: sqlite3.Connection) -> int:
    """The id of the first ``subtask`` call."""
    return cast("int", calls_of(db, "subtask")[0]["id"])


def _queue(client: FlaskClient) -> list[dict[str, object]]:
    """The messages the queue read returns on the user's lanes, oldest first."""
    response = client.get("/api/threads/queue", query_string={"type": "user"})
    assert response.status_code == 200, response.get_data(as_text=True)
    body = cast("dict[str, object]", response.get_json())
    result = cast("dict[str, object]", body["result"])
    return cast("list[dict[str, object]]", result["messages"])


def test_reply_after_the_caller_finished_opens_a_new_user_turn(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], db: sqlite3.Connection,
) -> None:
    """The caller answers and finishes while its subtask still works; the
    subtask's answer then arrives as the opening message of a new user turn,
    labelled with the subtask's number, and that turn answers it. The caller's
    pill points at the subtask, which no longer works; the subtask's thread
    opens with the task, labelled as Chalie's."""
    client, _db, _store = authed_client
    held = Held(text(_ANSWER))
    summary = "Listing the primes below 6"
    start = calls(tool("subtask", action="start", instructions=_TASK, act_summary=summary))
    provider = ChannelProvider(chat=[start, text("Started it."), text("Got the reply.")], subtask=[held])

    with patched(provider):
        parent = begin(UserConfig(), "find the primes below 6 in the background")
        parent.result()
        wait(held.entered, "the subtask's provider call")
        held.gate.set()

    assert held.opened
    assert provider.unused() == {}
    call_id = _first_call(db)
    [reply] = replies(db, call_id)
    channel, n = child(db, _SUBTASK, call_id)
    number = agent_number(channel)
    assert number != n
    assert (reply["content"], reply["joined"]) == (_ANSWER, 0)
    assert reply["turn_id"] != parent.turn_id
    assert execution(channel, n).state == TurnExecution.COMPLETED
    assert execution(_USER, reply["turn_id"]).state == TurnExecution.COMPLETED
    assert f"Reply from subtask #{number}" in provider.texts("chat")[-1]
    # The chat's call returned at once with the subtask's number and the label
    # its answer arrives under, written as that label writes them — never the
    # answer itself.
    started = cast("str", calls_of(db, "subtask")[0]["result"])
    assert started == (
        "[subtask(status=success)]\n"
        f'Subagent subtask #{number} has been spawned. It will reply to you once it\'s done as '
        f'"Reply from subtask #{number}". Acknowledge to the user that the agent has been spawned '
        "and you'll be invoked automatically once it replies.\n"
        "[end:subtask]"
    )

    opener = messages(block(client, f"/api/threads/{reply['turn_id']}"))[0]
    assert (opener["role"], opener["content"]) == ("user", _ANSWER)
    # The reply carries plain data for the interface to word — the subagent's
    # tool and the summary of the call that started it — and never the label
    # the model reads.
    assert opener["reply_from"] == {"tool_name": "subtask", "summary": summary, "kind": "reply"}
    assert opener.get("speaker") is None
    parent_block = block(client, f"/api/threads/{parent.turn_id}")
    assert chip(parent_block, "subtask")["delegate"] == {
        "channel": channel, "turn_id": n, "working": False, "crashed": False, "cancelled": False,
    }
    task = messages(block(client, f"/api/threads/{n}?channel={channel}"))[0]
    assert (task["content"], task["speaker"]) == (_TASK, "Task from Chalie")


def test_a_reply_while_the_caller_still_works_waits_and_opens_a_turn_of_its_own(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], db: sqlite3.Connection,
) -> None:
    """A subtask that finishes while its caller is mid-call does not join the
    caller's turn: its answer waits in the chat's queue — the queue read over
    HTTP shows the waiting row there, with the subtask's own channel as its
    sender and the plain ``reply_from`` data the interface words into the
    label; the caller ends on the call it was making, and then the answer
    opens a user turn of its own, which answers it."""
    client, _db, _store = authed_client
    caller_held = Held(text("Done for now."))
    subtask_held = Held(text(_ANSWER))
    provider = ChannelProvider(chat=[_START, caller_held, text("Got the reply.")], subtask=[subtask_held])

    with patched(provider):
        parent = begin(UserConfig(), "find the primes below 6 in the background")
        wait(caller_held.entered, "the caller's second provider call")
        wait(subtask_held.entered, "the subtask's provider call")
        subtask_held.gate.set()
        assert subtask_held.thread is not None
        subtask_held.thread.join(timeout=WAIT_S)
        assert not subtask_held.thread.is_alive(), "the subtask's turn did not end"
        call_id = _first_call(db)
        channel, _n = child(db, _SUBTASK, call_id)
        waiting = db.execute(
            "SELECT message, tool_call_id FROM message_queue WHERE channel = ? ORDER BY id", (_USER,),
        ).fetchall()
        assert [(r["message"], r["tool_call_id"]) for r in waiting] == [(_ANSWER, call_id)]
        # The same waiting row, read back through the queue endpoint while it
        # waits: the subtask's own channel as its sender, and the plain data
        # the interface words into the "Reply from subtask #N" label — the
        # tool that started it and the summary of the call (none was given) —
        # never the label the model reads.
        [row] = _queue(client)
        assert (row["thread_id"], row["role"], row["message"], row["attachments"]) == (
            0, channel, _ANSWER, [],
        )
        assert row["reply_from"] == {"tool_name": "subtask", "summary": "", "kind": "reply"}
        assert replies(db, call_id) == []
        caller_held.gate.set()
        parent.result()
        drain()

    assert caller_held.opened and subtask_held.opened
    assert provider.unused() == {}
    [reply] = replies(db, call_id)
    assert (reply["content"], reply["turn_id"] != parent.turn_id, reply["joined"]) == (_ANSWER, True, 0)
    assert db.execute("SELECT COUNT(*) FROM message_queue").fetchone()[0] == 0
    assert f"Reply from subtask #{agent_number(channel)}" in provider.texts("chat")[-1]
    for turn_id, said in ((parent.turn_id, "Done for now."), (reply["turn_id"], "Got the reply.")):
        assert execution(_USER, turn_id).state == TurnExecution.COMPLETED
        count = db.execute(
            "SELECT COUNT(*) FROM turn_executions WHERE channel = ? AND turn_id = ?", (_USER, turn_id),
        ).fetchone()[0]
        assert count == 1
        final = db.execute(
            "SELECT content FROM transcript WHERE channel = ? AND turn_id = ? AND role = 'assistant' "
            "ORDER BY id DESC LIMIT 1",
            (_USER, turn_id),
        ).fetchone()
        assert final["content"] == said


def test_a_subtask_cannot_start_a_subtask(db: sqlite3.Connection) -> None:
    """A subtask's own ``subtask`` call is refused: no second subtask opens,
    the refusal is what the subtask sees next, and it still answers its
    caller."""
    nested = Held(calls(tool("subtask", action="start", instructions="count to three")))
    provider = ChannelProvider(
        chat=[_START, text("Started it."), text("Got the reply.")],
        subtask=[nested, text("I did it myself.")],
    )

    with patched(provider):
        parent = begin(UserConfig(), "find the primes below 6 in the background")
        parent.result()
        wait(nested.entered, "the subtask's provider call")
        nested.gate.set()

    assert nested.opened
    assert provider.unused() == {}
    started = calls_of(db, "subtask")
    assert len(started) == 2
    refused = started[1]
    assert refused["state"] == ToolCall.ERROR
    assert "code=subtask-nested" in refused["result"]
    linked = db.execute(
        "SELECT COUNT(*) FROM transcript WHERE channel >= ? AND channel < ? AND tool_call_id IS NOT NULL",
        (f"{_SUBTASK}:", f"{_SUBTASK};"),
    ).fetchone()[0]
    assert linked == 1
    assert "subtask-nested" in provider.texts("subtask")[-1]
    [reply] = replies(db, cast("int", started[0]["id"]))
    assert reply["content"] == "I did it myself."


def test_stopping_the_caller_stops_its_subtask_without_a_reply(db: sqlite3.Connection) -> None:
    """Stopping a caller mid-turn stops the subtask it started as well, marked
    as stopped by its caller, and the subtask sends nothing back: no one is
    waiting for its answer."""
    caller_held = Held(text("Done for now."))
    subtask_held = Held(text(_ANSWER))
    provider = ChannelProvider(chat=[_START, caller_held], subtask=[subtask_held])

    with patched(provider):
        parent = begin(UserConfig(), "find the primes below 6 in the background")
        wait(caller_held.entered, "the caller's second provider call")
        wait(subtask_held.entered, "the subtask's provider call")
        TurnExecutionService.cancel_turn(_USER, parent.turn_id)
        caller_held.gate.set()
        subtask_held.gate.set()
        parent.result()

    assert caller_held.opened and subtask_held.opened
    call_id = _first_call(db)
    channel, n = child(db, _SUBTASK, call_id)
    caller = execution(_USER, parent.turn_id)
    assert (caller.state, caller.stop_reason) == (TurnExecution.CANCELLED, None)
    subtask = execution(channel, n)
    assert (subtask.state, subtask.stop_reason) == (TurnExecution.CANCELLED, "parent stopped")
    assert replies(db, call_id) == []


def test_a_stopped_subtask_tells_its_caller(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], db: sqlite3.Connection,
) -> None:
    """A subtask stopped on its own — its caller still fine — sends a notice
    that it was cancelled, and the caller's history shows its call's subtask
    as stopped, not crashed."""
    client, _db, _store = authed_client
    held = Held(text(_ANSWER))
    provider = ChannelProvider(chat=[_START, text("Started it."), text("Noted.")], subtask=[held])

    with patched(provider):
        parent = begin(UserConfig(), "find the primes below 6 in the background")
        parent.result()
        wait(held.entered, "the subtask's provider call")
        call_id = _first_call(db)
        channel, n = child(db, _SUBTASK, call_id)
        TurnExecutionService.cancel_turn(channel, n)
        held.gate.set()

    assert held.opened
    assert provider.unused() == {}
    subtask = execution(channel, n)
    assert (subtask.state, subtask.stop_reason) == (TurnExecution.CANCELLED, None)
    [reply] = replies(db, call_id)
    assert reply["content"] == CANCELLED_TEXT
    assert reply["turn_id"] != parent.turn_id
    assert chip(block(client, f"/api/threads/{parent.turn_id}"), "subtask")["delegate"] == {
        "channel": channel, "turn_id": n, "working": False, "crashed": False, "cancelled": True,
    }


def test_a_crashed_subtask_tells_its_caller(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], db: sqlite3.Connection,
) -> None:
    """A subtask whose provider fails on every attempt crashes, and its caller
    is told it crashed; the caller's history shows its call's subtask as
    crashed, not stopped."""
    client, _db, _store = authed_client
    boom = RuntimeError("boom")
    first = Held(boom)
    script: list[Entry] = [first, *(raises(boom) for _ in range(_MAX_PROVIDER_ATTEMPTS - 1))]
    provider = ChannelProvider(chat=[_START, text("Started it."), text("Noted.")], subtask=script)

    with patched(provider):
        parent = begin(UserConfig(), "find the primes below 6 in the background")
        parent.result()
        wait(first.entered, "the subtask's provider call")
        first.gate.set()

    assert first.opened
    assert provider.unused() == {}
    assert len(provider.texts("subtask")) == _MAX_PROVIDER_ATTEMPTS
    call_id = _first_call(db)
    channel, n = child(db, _SUBTASK, call_id)
    subtask = execution(channel, n)
    assert (subtask.state, subtask.stop_reason) == (TurnExecution.CRASHED, _EXHAUSTED)
    [reply] = replies(db, call_id)
    assert reply["content"] == CRASHED_TEXT
    assert chip(block(client, f"/api/threads/{parent.turn_id}"), "subtask")["delegate"] == {
        "channel": channel, "turn_id": n, "working": False, "crashed": True, "cancelled": False,
    }


def test_the_memory_step_after_a_subtask_answers_no_one(
    real_memory_step: None, db: sqlite3.Connection, caplog: pytest.LogCaptureFixture,
) -> None:
    """With the real memory step armed, a finished subtask's settle runs a
    memory step on the subtask's own channel, in a turn of its own. Only the
    subtask's own turn answers the caller: exactly one reply reaches it, and
    nothing fails trying to report the memory step's turn to a caller it does
    not have."""
    held = Held(text(_ANSWER))
    provider = ChannelProvider(chat=[_START, text("Started it."), text("Got the reply.")], subtask=[held])

    with patched(provider):
        parent = begin(UserConfig(), "find the primes below 6 in the background")
        parent.result()
        wait(held.entered, "the subtask's provider call")
        held.gate.set()

    assert held.opened
    assert provider.unused() == {}
    channel, n = child(db, _SUBTASK, _first_call(db))
    [memory] = _memory_turns(db, channel)
    assert memory != n
    assert execution(channel, memory).state == TurnExecution.COMPLETED
    assert _all_replies(db) == [_ANSWER]
    assert _errors(caplog, "controllers.message_processor") == []


def test_boot_tells_a_cut_off_subtask_s_caller_once_and_a_cut_off_memory_step_no_one(
    db: sqlite3.Connection, caplog: pytest.LogCaptureFixture,
) -> None:
    """The process dies with two turns open on subtasks' own channels: a
    subtask mid-call, and the memory step of an earlier subtask that had
    already answered. Boot closes both as cut off by the restart and tells the cut-off
    subtask's caller exactly once that it crashed, in a new user turn that answers it; the
    memory step's turn has no caller, so it gets no notice and nothing fails
    trying to send one."""
    first = Held(text(_ANSWER))
    subtask: list[Entry] = [first, dies]
    background: list[Entry] = [dies]
    provider = ChannelProvider(
        chat=[
            _START, text("Started it."), text("Got the reply."),
            _START, text("Started another."), text("Noted."),
        ],
        subtask=subtask,
        background=background,
    )

    with patched(provider), process_deaths_expected():
        begin(UserConfig(), "find the primes below 6 in the background").result()
        wait(first.entered, "the first subtask's provider call")
        first.gate.set()
        drain()
        answered_id = _first_call(db)
        assert [r["content"] for r in replies(db, answered_id)] == [_ANSWER]
        answered = child(db, _SUBTASK, answered_id)
        ids = Transcript.ids_for_turn(answered.channel, answered.turn_id)
        MessageProcessor.process(memory_step_config(UserSubtaskConfig().on_channel(answered.channel), ids)).result()
        caller = begin(UserConfig(), "now find the primes below 10 in the background")
        caller.result()
        drain()
        cut_id = cast("int", calls_of(db, "subtask")[1]["id"])
        cut = child(db, _SUBTASK, cut_id)
        assert cut.channel != answered.channel
        [memory] = _memory_turns(db, answered.channel)
        assert sorted((r.channel, r.turn_id) for r in TurnExecution.open_rows()) == sorted([
            (answered.channel, memory), cut,
        ])

        swept = MessageProcessor(config_for(ConfigTypeEnum.USER)).turn_execution_service.sweep_orphaned()
        _reply_to_swept_delegates(swept)

    assert first.opened
    assert provider.unused() == {}
    assert sorted((r.channel, r.turn_id, r.state, r.stop_reason) for r in swept) == sorted([
        (answered.channel, memory, TurnExecution.CRASHED, "process death"),
        (*cut, TurnExecution.CRASHED, "process death"),
    ])
    [notice] = replies(db, cut_id)
    assert _all_replies(db) == [_ANSWER, CRASHED_TEXT]
    assert notice["turn_id"] != caller.turn_id
    assert notice["joined"] == 0
    assert execution(_USER, cast("int", notice["turn_id"])).state == TurnExecution.COMPLETED
    assert _errors(caplog, "run") == []
    assert list(TurnExecution.open_rows()) == []


def test_a_scheduled_task_waits_for_its_subtask_and_ends_once(db: sqlite3.Connection) -> None:
    """A scheduled task can start a subtask, and it waits for it. The
    ``subtask`` tool its turn is sent can only start one and says the call
    waits, while the chat — asked while the schedule waits, and looking the
    tool up the same way — is sent the same single action and told the answer
    arrives later. The start ends with the
    subtask's answer and nothing in front of it, the schedule's model reads
    that answer on its next step, nothing is sent back to the schedule's
    thread or to the user's conversation, and the schedule's turn ends once —
    one execution, one finished frame, after the subtask's."""
    held = Held(text(_ANSWER))

    provider = ChannelProvider(
        chat=[
            calls(tool("find_tools", query=["subtask"])),
            _START,
            calls(tool("find_tools", query=["subtask"])),
            text("Nothing to report yet."),
            text("Status: the primes are listed."),
        ],
        subtask=[held],
    )

    with listening() as listener, patched(provider):
        schedule = MessageProcessor.process(ScheduledConfig(), "write a status update")
        wait(held.entered, "the subtask's provider call")
        begin(UserConfig(), "what is the schedule doing?").result()
        held.gate.set()
        schedule.result()

    assert held.opened
    assert provider.unused() == {}

    # What each turn was sent, read off its own requests.
    before_discovery, *sent = provider.definitions("chat", "subtask", "write a status update")
    assert before_discovery is None
    assert len(sent) == 2
    for description, actions, params in map(as_sent, sent):
        assert actions == ["start"]
        assert params == {"action", "instructions", "act_summary"}
        assert "waits" in description
        assert "Reply from" not in description
    chat_before_discovery, *chat_sent = provider.definitions("chat", "subtask", "what is the schedule doing?")
    assert chat_before_discovery is None
    assert len(chat_sent) == 1
    for description, actions, params in map(as_sent, chat_sent):
        assert actions == ["start"]
        assert params == {"action", "instructions", "act_summary"}
        assert "Reply from subtask #N" in description

    [start] = calls_of(db, "subtask")
    call_id = cast("int", start["id"])
    channel, n = child(db, _SUBTASK, call_id)
    assert start["state"] == ToolCall.DONE, start["result"]
    assert start["result"].split("\n")[1:-1] == [_ANSWER]
    assert _ANSWER in provider.texts("chat")[-1]
    assert replies(db, call_id, _SCHEDULE) == []
    assert replies(db, call_id) == []

    executions = db.execute(
        "SELECT state, ended_at FROM turn_executions WHERE channel = ? AND turn_id = ?",
        (_SCHEDULE, schedule.turn_id),
    ).fetchall()
    assert [r["state"] for r in executions] == [TurnExecution.COMPLETED]
    ended = [
        f["state"] for f in listener.frames
        if "cancel_requested" in f and f.get("channel") == _SCHEDULE and f.get("turn_id") == schedule.turn_id
        and f["state"] != TurnExecution.WORKING
    ]
    assert ended == [TurnExecution.COMPLETED]
    subtask_ended = execution(channel, n).ended_at
    assert subtask_ended is not None and subtask_ended <= executions[0]["ended_at"]
    assert len(provider.texts("subtask")) == 1
