"""Feature tests: a subagent the person's chat spawned sends the chat a
message, and the chat's reply opens the subagent's next turn.

* Every kind of subagent the chat spawns — a subtask, a ``web_search``, a
  ``web_browse``, a ``code_agent`` — reads its task, the person's message as
  context and that it may ask, and ``message_parent`` is offered to it.
* The call returns "Message sent." at once. On every later step of that turn
  the subagent reads that it is invoked again once the reply lands — never
  stored — and the turn, ending on that call, posts nothing back and leaves
  the subagent waiting. The message lands in the thread that spawned the
  subagent, opening a new run of it, labelled for the chat's model as a
  message from that subagent and asking for a reply, with
  ``message_subagent`` offered on that turn; later chat turns read it bare.
  The chat's reply opens the subagent's next turn on its own channel, which
  reads its earlier turn bare and the reply beside the question it sent; its
  answer comes back into that same thread, and the subagent is
  done. A message the chat sends a subagent whose turn before asked nothing
  is read word for word. What the person sees — the stored row, the thread
  read over HTTP and every websocket frame — carries only the message's text
  and which subagent sent it.
* A message sent while the chat's turn is still working queues behind it and
  opens the chat's next turn once that turn ends; that turn reads it labelled
  and is offered ``message_subagent``.
* Any other chat turn that opens while the subagent waits reads the reminder
  naming it right after its input line, on every step. The reminder is worked
  out once as the turn opens, so a subagent the chat replies to mid-turn stays
  named until that turn ends. Nothing keeps it: not the person's rows, the
  thread read over HTTP, any frame, the chat's history or what the memory
  step reads.
* Stopping the subagent that asked — by the chat's ``stop_subagent`` or by the
  person's stop of its turn — ends it cancelled, and the next turn's reminder
  no longer names it. The chat's own stop sends nothing back; the person's
  stop tells the chat the session was cancelled.
* The person's stop of the chat turn the message opened leaves the subagent
  waiting: the person's next message reads the reminder naming it. Once the
  chat has replied in that turn, the same stop also stops the subagent turn
  the reply opened, which ends cancelled with its caller and sends nothing
  back.
* A ``web_search`` or a subtask a scheduled task or an outside agent spawned
  is waited for, so it holds no ``message_parent``: it reads its task, its
  caller's message as context and that it should finish, is not offered the
  tool, and a call to it is refused as an unknown tool and posts nothing.
* A restart while the subagent posts its message leaves it, and the chat turn
  its message opened, for the next boot: the sweep ends both, the chat is told
  the session crashed, and no reminder names the subagent.

Drives real turns against the real, fully migrated SQLite DB, observed through
the real socket registry and read back through the real Flask app. The only
substitution is the LLM network boundary
(``services.provider_service.build_client``), answered from one script per
channel, every script used up by the end of a test. A step is held on an event
while another turn acts, never timed with a sleep.
"""

from __future__ import annotations

import json
import sqlite3
import threading
from typing import cast

import pytest
from flask.testing import FlaskClient

from abilities.code_agent import CodeAgentAbility
from abilities.find_tools import FindToolsAbility
from abilities.message_parent import WAITING_REMINDER, MessageParentAbility
from abilities.message_subagent import MessageSubagentAbility
from abilities.stop_subagent import StopSubagentAbility
from abilities.subtask import SubtaskAbility
from abilities.web_browse import WebBrowseAbility
from abilities.web_search import WebSearchAbility
from configs.channels import config_for
from configs.channels.scheduled import ScheduledConfig
from configs.channels.user import UserConfig
from configs.enums.channels import Channel
from configs.enums.config_type import ConfigTypeEnum
from controllers.message_processor import MessageProcessor
from models.agent import Agent
from models.message_queue import MessageQueue
from models.provider_response import ProviderResponse
from models.tool_call import ToolCall
from models.turn_execution import TurnExecution
from run import _backfill_redesign_columns, _reply_to_swept_delegates
from services.agent_service import CANCELLED_TEXT, CRASHED_TEXT
from services.turn_execution_service import STOP_REASON_PARENT_STOPPED, STOP_REASON_PROCESS_DEATH
from tests._delegates import (
    WAIT_S,
    ChannelProvider,
    Entry,
    Held,
    ProcessDeath,
    agent_number,
    begin,
    block,
    calls,
    calls_of,
    child,
    delegate_channel,
    drain,
    execution,
    execution_states,
    listening,
    loads,
    messages,
    patched,
    process_deaths_expected,
    replies,
    text,
    tool,
    turn_threads,
    wait,
)
from tests.test_agent_tools import _answer, _executions, _find_agent_tools, _input_rows
from tests.test_delegate_waits import _AGENT, _blocked, _talk

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider", "earlier_agents")]

_SCHEDULE_ID = 7
_USER = Channel.USER.value
_SCHEDULE = Channel.SCHEDULE.value
_SUBTASK = Channel.DELEGATE_SUBTASK.value
_WEB = WebSearchAbility.NAME
_WEB_CHANNEL = delegate_channel(_WEB)

_TASK = "find this week's news about the river bridge"
_SUMMARY = "Searching the bridge news"
_QUESTION = "Which bridge do you mean, the old one or the new one?"
_WAITS = "I need to know which bridge first."
_REPLY = "the old stone bridge"
_ANSWER = "The old stone bridge reopened in March."
_ONE_MORE = "is the new one open yet?"
_ANSWER_AGAIN = "The new bridge opens in June."

_ASKS = (
    "You have been spawned by another agent to perform the `task` above. Perform this ask to the best of your "
    f"ability. If you need to ask questions or provide status updates use the `{MessageParentAbility.NAME}`. "
    "Only provide updates and ask questions if you take decisions or change anything from the provided plan of "
    "action. If the task is clear and you can complete it exactly as described simply finish it and your "
    "response will automatically reach the agent that spawned you."
)
_FINISH = (
    "You have been spawned by another agent to perform the `task` above. Perform this ask to the best of your "
    "ability. Simply finish it and your response will automatically reach the agent that spawned you."
)
_SENT = "Message sent."
_FOLLOW_UP = (
    "You'll be invoked again once the reply lands. "
    "If there is nothing else you can do without the answer just stop."
)


def _first_turn(task: str, context: str, *, asks: bool) -> str:
    """*task* as a subagent reads it on its first turn: with *context*, the
    first row of the turn that spawned it, and told it may ask, or only to
    finish."""
    return (
        f"## Task\n{task}\n\n"
        "## Context\n"
        "Below is a snippet of what the parent agent is working on so you can better orient yourself on this task;\n"
        f"{context}\n\n"
        f"## Instructions\n{_ASKS if asks else _FINISH}"
    )


def _answered(sent: str, response: str) -> str:
    """The chat's *response* as a subagent reads it on the turn it opens,
    beside what the subagent last *sent* the chat."""
    return (
        f"## What you sent to the parent agent\n{sent}\n\n"
        f"## Parent response\n{response}\n\n"
        "## Instructions\n"
        "Use the response to continue your work if anything else is left pending. Do not acknowledge the receipt "
        "of this message, simply carry on whatever is left if any. Your final response will be delivered "
        "automatically to the parent agent."
    )


def _from_subagent(n: int, message: str) -> str:
    """The *message* subagent *n* sent, as the chat reads it on the turn it
    opens."""
    return (
        f"Agent {n} has sent the following message; {message}.\n---\n\n"
        f"Reply to the agent by using the {MessageSubagentAbility.NAME} to acknowledge the receipt of this message. "
        "If they have questions or you need to provide additional context, do so. If everything is clear and no "
        "follow up is needed simply acknowledge receipt."
    )


def _sent_to(n: int) -> str:
    """What ``message_subagent`` returns for a message to the search *n*."""
    return f'Message sent to subagent {_WEB} #{n}. Its reply will reach you as "Reply from {_WEB} #{n}".'


def _start(tool_name: str) -> ProviderResponse:
    """The call that spawns a *tool_name* subagent on :data:`_TASK`."""
    if tool_name == SubtaskAbility.NAME:
        return calls(loads(tool_name), tool(tool_name, action="start", instructions=_TASK))
    return calls(loads(tool_name), tool(tool_name, instructions=_TASK))


def _route(tool_name: str) -> str:
    """The script that answers a chat-spawned *tool_name* subagent."""
    return "subtask" if tool_name == SubtaskAbility.NAME else tool_name


def _ask() -> ProviderResponse:
    return calls(tool(MessageParentAbility.NAME, message=_QUESTION))


def _spawn() -> ProviderResponse:
    return calls(loads(_WEB), tool(_WEB, instructions=_TASK, act_summary=_SUMMARY))


def _the_search() -> Agent:
    """The one subagent the chat spawned, whatever its status."""
    [agent] = Agent.filter("spawned_by_channel", _USER).get()
    return agent


def _reply_to_it(seen: dict[str, int]) -> ProviderResponse:
    """The chat's reply to the one subagent it spawned, whose number it notes."""
    agent = _the_search()
    seen["n"] = agent.agent_id
    return calls(loads(MessageSubagentAbility.NAME), tool(MessageSubagentAbility.NAME, agent_id=agent.agent_id, message=_REPLY))


def _stop_it(seen: dict[str, int]) -> ProviderResponse:
    """The chat's stop of the one subagent it spawned, whose number it notes."""
    agent = _the_search()
    seen["n"] = agent.agent_id
    return calls(tool(StopSubagentAbility.NAME, agent_id=agent.agent_id))


def _carrying(db: sqlite3.Connection, call_id: int) -> int:
    """How many rows, on any channel, carry the call *call_id*."""
    return cast("int", db.execute(
        "SELECT COUNT(*) FROM transcript WHERE tool_call_id = ?", (str(call_id),),
    ).fetchone()[0])


def _the_one(reads: list[str], said: str) -> int:
    """The index of the one read that contains *said*."""
    found = [i for i, read in enumerate(reads) if said in read]
    assert len(found) == 1, f"{len(found)} reads contain {said!r}"
    return found[0]


def _reminder(*agents: str) -> str:
    """The waiting reminder naming *agents* (``"web_search #3"``), in order."""
    return WAITING_REMINDER.format(agents=", ".join(agents))


def _reminds(read: str) -> bool:
    """Whether *read* carries the waiting reminder, whoever it names."""
    return WAITING_REMINDER.split("{agents}")[0] in read


def _reply_rows(client: FlaskClient, turn_id: int) -> list[dict[str, object]]:
    """The messages of one thread the person's feed shows as sent by a subagent."""
    return [m for m in messages(block(client, f"/api/threads/{turn_id}")) if m.get("reply_from")]


def _queue(client: FlaskClient) -> list[dict[str, object]]:
    """The messages the queue read returns on the user's lanes, oldest first."""
    response = client.get("/api/threads/queue", query_string={"type": "user"})
    assert response.status_code == 200, response.get_data(as_text=True)
    body = cast("dict[str, object]", response.get_json())
    result = cast("dict[str, object]", body["result"])
    return cast("list[dict[str, object]]", result["messages"])


def test_a_subagent_asks_the_chat_and_the_chats_reply_opens_its_next_turn(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """The chat spawns a ``web_search`` and ends its turn. The search reads its
    task with the person's message as context and that it may ask. It asks a
    question: the call returns at once, the search reads that it is invoked
    again once the reply lands, and its turn ends posting nothing back, the
    search waiting. The question opens a turn on the chat, which reads it
    labelled and asking for a reply; the chat replies with
    ``message_subagent``, offered on that turn. The reply opens the search's
    next turn, which reads its first turn bare and the reply beside the
    question it sent, and answers; the answer comes back to the chat on a turn
    of its own, which reads the question bare among its previous messages.
    Messaged once more, the search reads that message word for word — its turn
    before sent the chat nothing — after its task and the reply, bare. Every
    stored row keeps the bare text."""
    client, db, _store = authed_client
    asking = Held(_ask())
    seen: dict[str, int] = {}
    provider = ChannelProvider(
        chat=[
            _spawn(), text("Started."), lambda: _reply_to_it(seen), text("Told it."), _find_agent_tools(),
            lambda: calls(tool(MessageSubagentAbility.NAME, agent_id=seen["n"], message=_ONE_MORE)),
            text("Asked it."), text("Noted."),
        ],
        web_search=[asking, text(_WAITS), text(_ANSWER), text(_ANSWER_AGAIN)],
    )

    with listening() as listener, patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()

    assert asking.opened and provider.unused() == {}
    assert [f for f in listener.frames if f.get("type") == "ask_opened"] == []
    assert _blocked(db) == []
    n = seen["n"]
    [spawn] = calls_of(db, _WEB)
    spawn_id = cast("int", spawn["id"])
    searcher, turn = child(db, _WEB_CHANNEL, spawn_id)
    assert agent_number(searcher) == n
    [asked] = calls_of(db, MessageParentAbility.NAME)
    assert _answer(asked) == ("success", None, _SENT)
    sent, steered = calls_of(db, MessageSubagentAbility.NAME)
    sent_id = cast("int", sent["id"])
    steered_id = cast("int", steered["id"])
    assert _answer(sent) == _answer(steered) == ("success", None, _sent_to(n))

    # The search read its task with the person's message as context and that
    # it may ask, with the tool to; after asking, and only on that turn's later
    # step, it read when it runs again — never stored with the call's result.
    read = provider.read(_WEB)
    assert len(read) == 4
    assert f"Research query:\n{_first_turn(_TASK, 'find the bridge news', asks=True)}\n" in read[0]
    assert MessageParentAbility.NAME in provider.offered(_WEB)[0]
    assert [_FOLLOW_UP in r for r in read] == [False, True, False, False]
    assert _FOLLOW_UP not in cast("str", asked["result"])
    assert _input_rows(db, searcher, turn) == [(_TASK, False, str(spawn_id))]
    assert execution(searcher, turn).state == TurnExecution.COMPLETED

    # The reply opened the search's next turn on its own channel: the row
    # carries the chat's call and the reply alone. The search read its first
    # turn bare, then the reply beside the question it had sent.
    again = child(db, _WEB_CHANNEL, sent_id)
    assert again.channel == searcher and again.turn_id > turn
    assert _input_rows(db, searcher, again.turn_id) == [(_REPLY, False, str(sent_id))]
    assert _executions(searcher, again.turn_id) == 1
    assert execution(searcher, again.turn_id).state == TurnExecution.COMPLETED
    assert f"{_WEB}: {_TASK}\n" in read[2] and f"Assistant: {_WAITS}\n" in read[2]
    assert f"Research query:\n{_answered(_QUESTION, _REPLY)}\n" in read[2]
    assert "Message from Chalie" not in read[2] and "You have been spawned" not in read[2]

    # The message after its answer opened its third turn, which read it word
    # for word — that turn's previous one sent the chat nothing — after its
    # task and the reply, both bare.
    last = child(db, _WEB_CHANNEL, steered_id)
    assert last.channel == searcher and last.turn_id > again.turn_id
    assert _input_rows(db, searcher, last.turn_id) == [(_ONE_MORE, False, str(steered_id))]
    assert f"Research query:\n{_ONE_MORE}\n" in read[3]
    assert f"{_WEB}: {_TASK}\n" in read[3] and f"{_WEB}: {_REPLY}\n" in read[3]
    agent = cast("Agent", Agent.by_id(n))
    assert (agent.status, agent.turn_id) == (Agent.DONE, last.turn_id)

    # The message landed in the spawning thread, carrying its own call.
    [message] = replies(db, cast("int", asked["id"]))
    assert (message["content"], message["joined"]) == (_QUESTION, 0)
    assert message["turn_id"] == chat.turn_id
    # The chat's model read it labelled and asking for a reply, and was offered
    # the tool to reply on that turn — never on the turn that spawned it.
    chat_read = provider.read("chat")
    offered = provider.offered("chat")
    assert len(chat_read) == 8
    asks_for_a_reply = f"Message from {_WEB} #{n}: {_from_subagent(n, _QUESTION)}\n"
    assert asks_for_a_reply in chat_read[2]
    assert [MessageSubagentAbility.NAME in tools for tools in offered] == [
        False, False, True, True, False, True, True, False,
    ]
    assert asks_for_a_reply in chat_read[3] and _sent_to(n) in chat_read[3]
    # No read carries the waiting reminder: the only chat turn that could
    # begin while the search waited is the one its own message opened.
    assert not any(_reminds(r) for r in chat_read)

    # What the person sees carries only its text and which subagent sent it.
    [opener] = [m for m in _reply_rows(client, message["turn_id"]) if cast("dict[str, object]", m["reply_from"])["kind"] == "message"]
    assert opener["content"] == _QUESTION
    assert opener["reply_from"] == {"tool_name": _WEB, "summary": _SUMMARY, "kind": "message"}
    assert opener.get("speaker") is None
    frames = json.dumps(listener.frames)
    assert f"Message from {_WEB}" not in frames
    assert _FOLLOW_UP not in frames

    # Only the later turns' answers came back, each in the spawning thread:
    # the first turn ended on its question and posted nothing. The chat turn
    # the first answer opened read the question bare among its previous
    # messages.
    answer, answer_again = replies(db, spawn_id)
    assert (answer["content"], answer["joined"]) == (_ANSWER, 0)
    assert (answer_again["content"], answer_again["joined"]) == (_ANSWER_AGAIN, 0)
    assert answer["turn_id"] == answer_again["turn_id"] == chat.turn_id
    assert f"Reply from {_WEB} #{n}: {_ANSWER}" in chat_read[4]
    assert f"Message from {_WEB} #{n}: {_QUESTION}\n" in chat_read[4]
    assert f"Reply from {_WEB} #{n}: {_ANSWER_AGAIN}" in chat_read[7]


@pytest.mark.parametrize(
    "tool_name",
    (SubtaskAbility.NAME, WebSearchAbility.NAME, WebBrowseAbility.NAME, CodeAgentAbility.NAME),
)
def test_every_kind_of_subagent_the_chat_spawns_reads_that_it_may_message_the_chat(
    db: sqlite3.Connection, tool_name: str,
) -> None:
    """Whichever kind the chat spawns, the subagent reads who spawned it, its
    task, that it may message the chat with ``message_parent`` — which it is
    offered — and that its final output goes back on its own; the stored row
    keeps the bare task, and its answer comes back to the chat. (A ``pim``
    needs a connected mailbox, which a test connects through a vault.)"""
    route = _route(tool_name)
    scripts: dict[str, list[Entry]] = {"chat": [_start(tool_name), text("Started."), text("Noted.")], route: [text(_ANSWER)]}
    provider = ChannelProvider(**scripts)

    with listening(), patched(provider):
        chat = begin(UserConfig(), "look into the bridge news")
        chat.result()

    assert provider.unused() == {}
    [read] = provider.read(route)
    assert _first_turn(_TASK, "look into the bridge news", asks=True) in read
    [offered] = provider.offered(route)
    assert MessageParentAbility.NAME in offered
    [spawn] = calls_of(db, tool_name)
    spawn_id = cast("int", spawn["id"])
    kind = _SUBTASK if tool_name == SubtaskAbility.NAME else delegate_channel(tool_name)
    channel, turn = child(db, kind, spawn_id)
    assert _input_rows(db, channel, turn) == [(_TASK, False, str(spawn_id))]
    assert [r["content"] for r in replies(db, spawn_id)] == [_ANSWER]


def test_a_message_sent_while_the_chats_turn_works_queues_and_opens_its_next_turn(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], db: sqlite3.Connection,
) -> None:
    """The search asks while the chat's turn is still working, so the message
    waits in the chat's queue — the queue read over HTTP showing it there,
    with the search's own channel as its sender and the plain ``reply_from``
    data the interface words into the label — and opens the chat's next turn
    once that turn ends. That turn reads it labelled and is offered
    ``message_subagent``; the chat replies, and the search's answer comes back
    in the spawning thread. Whether the reply lands before or after the search's
    asking turn ends, the search goes from waiting back to running, and ends
    done."""
    client, _db, _store = authed_client
    seen: dict[str, int] = {}
    asked_for = threading.Event()
    asked = threading.Event()
    queue_ready = threading.Event()
    read_done = threading.Event()
    queued: list[tuple[str, int | None]] = []

    def wait_for_the_message() -> ProviderResponse:
        asked_for.set()
        wait(asked, "the search's step after it asked")
        queued.extend((q.message, q.tool_call_id) for q in MessageQueue.filter("channel", _USER).get())
        queue_ready.set()
        wait(read_done, "the test's read of the waiting message through the queue endpoint")
        return text("Searching now.")

    def ask_once_the_chat_waits() -> ProviderResponse:
        wait(asked_for, "the chat's second step")
        return _ask()

    def having_asked() -> ProviderResponse:
        asked.set()
        return text(_WAITS)

    provider = ChannelProvider(
        chat=[_spawn(), wait_for_the_message, lambda: _reply_to_it(seen), text("Told it."), text("Noted.")],
        web_search=[ask_once_the_chat_waits, having_asked, text(_ANSWER)],
    )

    with listening() as listener, patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        wait(queue_ready, "the search's message queued in the chat's lane")
        # The message still waits in the chat's queue: the chat's turn is
        # still working, so the turn it opens has not begun. Read it back
        # through the queue endpoint — the search's own channel as its
        # sender, and the plain data the interface words into the "Message
        # from web_search #N" label — the kind of subagent and the summary of
        # the call that spawned it, never the label the model reads.
        [row] = _queue(client)
        assert (row["thread_id"], row["role"], row["message"], row["attachments"]) == (
            chat.turn_id, _the_search().channel, _QUESTION, [],
        )
        assert row["reply_from"] == {"tool_name": _WEB, "summary": _SUMMARY, "kind": "message"}
        read_done.set()
        chat.result()

    assert provider.unused() == {}
    assert [f for f in listener.frames if f.get("type") == "ask_opened"] == []
    n = seen["n"]
    [spawn_call] = calls_of(db, _WEB)
    [asked_call] = calls_of(db, MessageParentAbility.NAME)
    asked_id = cast("int", asked_call["id"])
    assert _answer(asked_call) == ("success", None, _SENT)
    # The message waited in the chat's queue while its turn worked, and left
    # it to open the chat's next turn.
    assert queued == [(_QUESTION, asked_id)]
    assert MessageQueue.filter("channel", _USER).get() == []
    [message] = replies(db, asked_id)
    assert (message["content"], message["joined"]) == (_QUESTION, 0)
    assert message["turn_id"] == chat.turn_id
    [answer] = replies(db, cast("int", spawn_call["id"]))
    assert (answer["content"], answer["joined"]) == (_ANSWER, 0)
    assert answer["turn_id"] == chat.turn_id
    assert _executions(_USER, chat.turn_id) == 3

    chat_read = provider.read("chat")
    offered = provider.offered("chat")
    assert len(chat_read) == 5
    assert all(f"Message from {_WEB} #{n}" not in r for r in chat_read[:2])
    asks_for_a_reply = f"Message from {_WEB} #{n}: {_from_subagent(n, _QUESTION)}\n"
    assert asks_for_a_reply in chat_read[2]
    assert [MessageSubagentAbility.NAME in tools for tools in offered] == [False, False, True, True, False]
    assert asks_for_a_reply in chat_read[3]
    assert f"Reply from {_WEB} #{n}: {_ANSWER}" in chat_read[4]
    assert not any(_reminds(r) for r in chat_read)
    assert cast("Agent", Agent.by_id(n)).status == Agent.DONE


def test_stopping_a_subagent_that_waits_for_a_reply_ends_it_and_sends_nothing_back(
    db: sqlite3.Connection, real_memory_step: None,
) -> None:
    """The search asks and its turn ends waiting; the chat's turn its message
    opened ends without a reply, so the search still waits. The person's next
    message, sent into that thread, reads the message bare among its previous
    messages and the reminder naming the search after its input line, on
    every step — the step after the stop too, since the turn began with the
    search waiting. That turn stops the search: it ends cancelled and nothing
    is sent back. The memory step read the message but never the reminder,
    since what it reads goes into stored prose."""
    asking = Held(_ask())
    unanswered = Held(text("Let me think about that."))
    unanswered.gate.set()
    seen: dict[str, int] = {}

    provider = ChannelProvider(
        chat=[
            _spawn(),
            text("Started."),
            unanswered,
            calls(tool(FindToolsAbility.NAME, query=[StopSubagentAbility.NAME])),
            lambda: _stop_it(seen),
            text("Stopped it."),
        ],
        web_search=[asking, text(_WAITS)],
    )

    with listening() as listener, patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()
        wait(unanswered.entered, "the chat's turn the message opened")
        cast("threading.Thread", unanswered.thread).join(timeout=WAIT_S)
        cast("threading.Thread", asking.thread).join(timeout=WAIT_S)
        for step in [t for t in turn_threads() if t.name.startswith("memory-step-")]:
            step.join(timeout=WAIT_S)
        begin(UserConfig(), "stop the search", turn_id=chat.turn_id).result()

    assert asking.opened and provider.unused() == {}
    assert [f for f in listener.frames if f.get("type") == "ask_opened"] == []
    n = seen["n"]
    [spawn] = calls_of(db, _WEB)
    searcher, turn = child(db, _WEB_CHANNEL, cast("int", spawn["id"]))
    [stopped] = calls_of(db, StopSubagentAbility.NAME)
    assert _answer(stopped) == ("success", None, f"Subagent {_WEB} #{n} stopped.")
    [asked] = calls_of(db, MessageParentAbility.NAME)
    assert _answer(asked) == ("success", None, _SENT)

    chat_read = provider.read("chat")
    assert len(chat_read) == 6
    # The stop turn read the unanswered message bare among its previous
    # messages, and on each of its three steps the reminder after its input.
    assert f"Message from {_WEB} #{n}: {_QUESTION}\n" in chat_read[3]
    assert [i for i, r in enumerate(chat_read) if f"user: stop the search\n{_reminder(f'{_WEB} #{n}')}" in r] == [3, 4, 5]
    assert [i for i, r in enumerate(chat_read) if _reminds(r)] == [3, 4, 5]
    remembered = provider.read("background")
    assert any(_QUESTION in r for r in remembered)
    assert not any(_reminds(r) for r in remembered)

    assert len(provider.read(_WEB)) == 2
    assert cast("Agent", Agent.by_id(n)).status == Agent.CANCELLED
    assert execution(searcher, turn).state == TurnExecution.COMPLETED
    assert replies(db, cast("int", spawn["id"])) == []


def test_every_step_of_a_turn_that_began_while_a_subagent_waits_reads_the_reminder_and_nothing_keeps_it(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], real_memory_step: None,
) -> None:
    """The search asks and the chat's turn its message opened ends without a
    reply, so the search waits. The person then says "Hi" in that thread, and
    sends another message into it while the "Hi" turn works: the "Hi" turn reads "Hi"
    followed by the reminder naming the search, once, and never the message
    that waits; the turn that message opens when "Hi" ends began while the
    search still waited, so it reads the same reminder after it — while the
    stored rows, the thread read over HTTP, every websocket frame, the chat's
    history and what the memory step reads keep only the thread's own
    messages, never the reminder. The next turn, which stops the search, reads
    the reminder on every step, the one after the stop too; the person's
    message after that reads none, as did every turn before the search
    waited."""
    client, db, _store = authed_client
    asking = Held(_ask())
    unanswered = Held(text("Let me think about that."))
    unanswered.gate.set()
    greeting = Held(text("Hello!"))
    seen: dict[str, int] = {}

    provider = ChannelProvider(
        chat=[
            _spawn(),
            text("Started."),
            unanswered,
            greeting,
            text("Hello! Noted."),
            calls(tool(FindToolsAbility.NAME, query=[StopSubagentAbility.NAME])),
            lambda: _stop_it(seen),
            text("Stopped it."),
            text("Hi there."),
        ],
        web_search=[asking, text(_WAITS)],
    )

    with listening() as listener, patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()
        wait(unanswered.entered, "the chat's turn the message opened")
        cast("threading.Thread", unanswered.thread).join(timeout=WAIT_S)
        cast("threading.Thread", asking.thread).join(timeout=WAIT_S)
        hi = begin(UserConfig(), "Hi", turn_id=chat.turn_id)
        wait(greeting.entered, "the chat's turn the person said Hi in")
        joined = client.post(f"/api/threads/{hi.turn_id}", data={"text": "one more thing"})
        assert joined.status_code == 200, joined.get_data(as_text=True)
        greeting.gate.set()
        hi.result()
        drain()
        begin(UserConfig(), "stop the search", turn_id=chat.turn_id).result()
        begin(UserConfig(), "Hi again", turn_id=chat.turn_id).result()
        drain()

    assert asking.opened and provider.unused() == {}
    n = seen["n"]
    reminder = _reminder(f"{_WEB} #{n}")
    chat_read = provider.read("chat")
    # The "Hi" turn reads the reminder right after "Hi", and never the message
    # sent into it while it worked — that waited, and the turn it opened once
    # "Hi" ended began while the search still waited, so it reads the reminder
    # right after that message.
    [said_hi] = [i for i, r in enumerate(chat_read) if f"user: Hi\n{reminder}\n" in r]
    assert "one more thing" not in chat_read[said_hi]
    [read_waiting] = [i for i, r in enumerate(chat_read) if f"user: one more thing\n{reminder}\n" in r]
    assert read_waiting == said_hi + 1
    assert all(r.count(reminder) <= 1 for r in chat_read)
    # From "Hi" through the stop turn's step after the stop, every read
    # carries it; none before the search waited, and not the person's next
    # message once the search is stopped.
    stopped = _the_one(chat_read, f"Subagent {_WEB} #{n} stopped.")
    assert [i for i, r in enumerate(chat_read) if _reminds(r)] == list(range(said_hi, stopped + 1))
    assert f"user: stop the search\n{reminder}" in chat_read[stopped]
    hi_again = _the_one(chat_read, "user: Hi again")
    assert hi_again == stopped + 1 and not _reminds(chat_read[hi_again])

    # What the person sees, and what the memory step stores, keep the thread's
    # own messages — the person's and the search's question — never the reminder.
    own = ["find the bridge news", _QUESTION, "Hi", "one more thing", "stop the search", "Hi again"]
    assert [r["content"] for r in db.execute(
        "SELECT content FROM transcript WHERE channel = ? AND turn_id = ? AND role = 'user' ORDER BY id",
        (_USER, chat.turn_id),
    )] == own
    thread = messages(block(client, f"/api/threads/{chat.turn_id}"))
    assert [m["content"] for m in thread if m["role"] == "user"] == own
    assert not _reminds(json.dumps(listener.frames))
    assert not any(_reminds(r) for r in provider.read("background"))
    assert cast("Agent", Agent.by_id(n)).status == Agent.CANCELLED


def test_a_subagent_the_chat_replies_to_mid_turn_stays_in_the_reminder_until_the_turn_ends(
    db: sqlite3.Connection,
) -> None:
    """The search asks and waits. The person tells the chat what to answer, in
    the thread that spawned it: that message reads followed by the reminder,
    and the chat replies with ``message_subagent``, which opens the search's next turn at once and moves
    it to running. The turn's next step still reads the reminder — it names
    who waited when the turn began. The search then answers with the reply
    and is done, and the chat turn its answer opens reads no reminder."""
    asking = Held(_ask())
    unanswered = Held(text("Let me think about that."))
    unanswered.gate.set()
    seen: dict[str, int] = {}
    provider = ChannelProvider(
        chat=[_spawn(), text("Started."), unanswered, lambda: _reply_to_it(seen), text("Told it."), text("Noted.")],
        web_search=[asking, text(_WAITS), text(_ANSWER)],
    )

    with listening(), patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()
        wait(unanswered.entered, "the chat's turn the message opened")
        cast("threading.Thread", unanswered.thread).join(timeout=WAIT_S)
        cast("threading.Thread", asking.thread).join(timeout=WAIT_S)
        n = _the_search().agent_id
        assert cast("Agent", Agent.by_id(n)).status == Agent.WAITING
        begin(UserConfig(), "tell it the old stone bridge", turn_id=chat.turn_id).result()
        drain()

    assert asking.opened and provider.unused() == {}
    assert seen["n"] == n
    chat_read = provider.read("chat")
    told = [
        i for i, r in enumerate(chat_read)
        if f"user: tell it the old stone bridge\n{_reminder(f'{_WEB} #{n}')}\n" in r
    ]
    assert len(told) == 2
    assert [i for i, r in enumerate(chat_read) if _reminds(r)] == told
    assert _sent_to(n) in chat_read[told[1]]
    [spawn] = calls_of(db, _WEB)
    assert [r["content"] for r in replies(db, cast("int", spawn["id"]))] == [_ANSWER]
    assert cast("Agent", Agent.by_id(n)).status == Agent.DONE


def test_the_persons_stop_of_the_waiting_subagent_tells_the_chat_it_was_cancelled(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """While the chat's turn the message opened is working, and the search's
    turn is still on its step after asking, the person stops the search. It
    ends cancelled — not waiting, though its last call was the message — and
    the chat is told on its next turn that the session was cancelled; no
    turn's reminder names it."""
    client, db, _store = authed_client
    asking = Held(_ask())
    after_asking = Held(text(_WAITS))
    reading = Held(text("Let me check."))
    provider = ChannelProvider(
        chat=[_spawn(), text("Started."), reading, text("Okay.")],
        web_search=[asking, after_asking],
    )

    with listening(), patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()
        wait(reading.entered, "the chat's turn the message opened")
        wait(after_asking.entered, "the search's step after it asked")
        [spawn] = calls_of(db, _WEB)
        searcher, turn = child(db, _WEB_CHANNEL, cast("int", spawn["id"]))
        stop = client.delete(f"/api/threads/{turn}?channel={searcher}")
        assert stop.status_code == 200 and (stop.get_json() or {})["result"]["cancelled"] is True
        after_asking.gate.set()
        cast("threading.Thread", after_asking.thread).join(timeout=WAIT_S)
        reading.gate.set()

    assert asking.opened and after_asking.opened and reading.opened and provider.unused() == {}
    n = agent_number(searcher)
    [asked] = calls_of(db, MessageParentAbility.NAME)
    assert _answer(asked) == ("success", None, _SENT)
    assert len(provider.read(_WEB)) == 2
    assert cast("Agent", Agent.by_id(n)).status == Agent.CANCELLED
    assert execution(searcher, turn).state == TurnExecution.CANCELLED

    [message] = replies(db, cast("int", asked["id"]))
    [told] = replies(db, cast("int", spawn["id"]))
    assert (told["content"], told["joined"]) == (CANCELLED_TEXT, 0)
    assert told["turn_id"] == message["turn_id"] == chat.turn_id
    chat_read = provider.read("chat")
    assert len(chat_read) == 4
    assert f"Message from {_WEB} #{n}: {_from_subagent(n, _QUESTION)}\n" in chat_read[2]
    assert f"Reply from {_WEB} #{n}: {CANCELLED_TEXT}" in chat_read[3]
    assert not any(_reminds(r) for r in chat_read)


def test_the_persons_stop_of_the_chat_turn_a_message_opened_leaves_the_subagent_waiting(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """The chat's turn has ended when the search asks, so its message opens a
    run of the same thread, and the search's turn ends. While that chat turn
    works, the person stops it. The search is left alone: it stays waiting,
    nothing is sent back, and the person's next message into that thread reads
    the reminder naming it. The stopped run, which its message opened, read no
    reminder."""
    client, db, _store = authed_client
    asking = Held(_ask())
    reading = Held(text("Let me check."))
    provider = ChannelProvider(
        chat=[_spawn(), text("Started."), reading, text("Hello.")],
        web_search=[asking, text(_WAITS)],
    )

    with listening(), patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()
        wait(reading.entered, "the chat's turn the message opened")
        cast("threading.Thread", asking.thread).join(timeout=WAIT_S)
        [asked] = calls_of(db, MessageParentAbility.NAME)
        [message] = replies(db, cast("int", asked["id"]))
        opened = cast("int", message["turn_id"])
        stop = client.delete(f"/api/threads/{opened}")
        assert stop.status_code == 200 and (stop.get_json() or {})["result"]["cancelled"] is True
        reading.gate.set()
        cast("threading.Thread", reading.thread).join(timeout=WAIT_S)
        begin(UserConfig(), "Hi", turn_id=chat.turn_id).result()

    assert asking.opened and reading.opened and provider.unused() == {}
    assert opened == chat.turn_id
    # The spawning run, the stopped run the message opened, the "Hi" run.
    assert execution_states(_USER, opened) == [
        TurnExecution.COMPLETED, TurnExecution.CANCELLED, TurnExecution.COMPLETED,
    ]
    [spawn] = calls_of(db, _WEB)
    searcher, turn = child(db, _WEB_CHANNEL, cast("int", spawn["id"]))
    n = agent_number(searcher)
    assert _answer(asked) == ("success", None, _SENT)
    assert cast("Agent", Agent.by_id(n)).status == Agent.WAITING
    assert execution(searcher, turn).state == TurnExecution.COMPLETED
    assert replies(db, cast("int", spawn["id"])) == []
    chat_read = provider.read("chat")
    assert len(chat_read) == 4
    assert f"Message from {_WEB} #{n}: {_from_subagent(n, _QUESTION)}\n" in chat_read[2] and not _reminds(chat_read[2])
    assert f"user: Hi\n{_reminder(f'{_WEB} #{n}')}" in chat_read[3]


def test_the_persons_stop_of_the_chat_turn_after_it_replied_stops_the_turn_its_reply_opened(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """The search's message opens a chat turn, and the chat replies in it; the
    reply opens the search's next turn. While that chat turn and the search's
    new turn are both still working, the person stops the chat turn. The stop
    reaches the turn its reply opened: the search ends cancelled with its
    caller, and nothing is sent back."""
    client, db, _store = authed_client
    asking = Held(_ask())
    noting = Held(text("Noted."))
    finishing = Held(text(_ANSWER))
    seen: dict[str, int] = {}
    provider = ChannelProvider(
        chat=[_spawn(), text("Started."), lambda: _reply_to_it(seen), noting],
        web_search=[asking, text(_WAITS), finishing],
    )

    with listening(), patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()
        wait(noting.entered, "the chat's turn after its reply")
        wait(finishing.entered, "the search's turn the reply opened")
        [asked] = calls_of(db, MessageParentAbility.NAME)
        [message] = replies(db, cast("int", asked["id"]))
        opened = cast("int", message["turn_id"])
        n = seen["n"]
        assert cast("Agent", Agent.by_id(n)).status == Agent.RUNNING
        stop = client.delete(f"/api/threads/{opened}")
        assert stop.status_code == 200 and (stop.get_json() or {})["result"]["cancelled"] is True
        noting.gate.set()
        finishing.gate.set()
        cast("threading.Thread", finishing.thread).join(timeout=WAIT_S)

    assert asking.opened and noting.opened and finishing.opened and provider.unused() == {}
    assert opened == chat.turn_id
    assert execution(_USER, opened).state == TurnExecution.CANCELLED
    [spawn] = calls_of(db, _WEB)
    searcher, turn = child(db, _WEB_CHANNEL, cast("int", spawn["id"]))
    assert agent_number(searcher) == n
    assert execution(searcher, turn).state == TurnExecution.COMPLETED
    [sent] = calls_of(db, MessageSubagentAbility.NAME)
    again = child(db, _WEB_CHANNEL, cast("int", sent["id"]))
    assert again.channel == searcher and again.turn_id > turn
    ended = execution(searcher, again.turn_id)
    assert (ended.state, ended.stop_reason) == (TurnExecution.CANCELLED, STOP_REASON_PARENT_STOPPED)
    assert cast("Agent", Agent.by_id(n)).status == Agent.CANCELLED
    assert replies(db, cast("int", spawn["id"])) == []


@pytest.mark.parametrize(
    ("caller", "tool_name"),
    [
        ("schedule", WebSearchAbility.NAME),
        ("outside agent", WebSearchAbility.NAME),
        ("schedule", SubtaskAbility.NAME),
        ("outside agent", SubtaskAbility.NAME),
    ],
)
def test_a_subagent_its_caller_waits_for_holds_no_message_parent(
    db: sqlite3.Connection, caller: str, tool_name: str,
) -> None:
    """A ``web_search`` or a subtask a scheduled task or an outside agent
    spawned is waited for. It reads its task with its caller's message as
    context and only that it should finish, is not offered
    ``message_parent``, and a call to it is refused as an unknown tool, posting
    nothing anywhere; its answer reaches its caller as the call's result. (An
    outside agent's subtask is answered from the chat's script: its prompt
    carries neither a subagent's own system prompt nor the subtask's label.)"""
    subagent: list[Entry] = [_ask(), text(_ANSWER)]
    shared = caller == "outside agent" and tool_name == SubtaskAbility.NAME
    route = "chat" if shared else _route(tool_name)
    scripts: dict[str, list[Entry]] = (
        {"chat": [_start(tool_name), *subagent, text("Noted.")]} if shared
        else {"chat": [_start(tool_name), text("Noted.")], route: subagent}
    )
    provider = ChannelProvider(**scripts)

    with listening() as listener, patched(provider):
        if caller == "schedule":
            begin(ScheduledConfig(), "check the bridge news", turn_id=_SCHEDULE_ID).result()
        else:
            assert _talk("check the bridge news") == ["Noted."]

    assert provider.unused() == {}
    assert [f for f in listener.frames if f.get("type") == "ask_opened"] == []
    [spawn] = calls_of(db, tool_name)
    kind = _SUBTASK if tool_name == SubtaskAbility.NAME else delegate_channel(tool_name)
    agent = cast("Agent", Agent.by_id(agent_number(child(db, kind, cast("int", spawn["id"])).channel)))
    spawner = _SCHEDULE if caller == "schedule" else Channel.for_external_agent(_AGENT)
    assert agent.spawned_by_channel == spawner
    if caller == "schedule":
        assert agent.spawned_in_turn == _SCHEDULE_ID

    first = 1 if shared else 0
    assert _first_turn(_TASK, "check the bridge news", asks=False) in provider.read(route)[first]
    assert MessageParentAbility.NAME not in provider.offered(route)[first]
    [asked] = calls_of(db, MessageParentAbility.NAME)
    assert (asked["state"], asked["result"]) == (ToolCall.ERROR, f"Unknown tool: {MessageParentAbility.NAME}")
    assert _carrying(db, cast("int", asked["id"])) == 0
    assert db.execute("SELECT COUNT(*) FROM turn_executions WHERE channel = ?", (_USER,)).fetchone()[0] == 0
    assert _ANSWER in cast("str", spawn["result"])
    assert agent.status == Agent.DONE


def test_a_restart_while_a_subagent_posts_its_message_leaves_no_reminder_and_tells_the_chat(
    db: sqlite3.Connection,
) -> None:
    """The process dies the moment the search's message has opened a turn on
    the chat, before that turn runs. The next boot's backfill, sweep and
    notices end the search failed and the chat's turn crashed, close the
    ``message_parent`` call, and tell the chat the session crashed; no read
    of the chat carries the reminder, since the search failed."""
    asking = Held(_ask())
    died = threading.Event()

    def die_as_the_message_opens_a_turn(frame: dict[str, object]) -> None:
        if (
            not died.is_set() and threading.current_thread() is asking.thread
            and frame.get("state") == TurnExecution.WORKING
        ):
            died.set()
            raise ProcessDeath

    provider = ChannelProvider(
        chat=[_spawn(), text("Started."), text("It crashed.")],
        web_search=[asking],
    )

    with process_deaths_expected(), listening(die_as_the_message_opens_a_turn), patched(provider):
        chat = begin(UserConfig(), "find the bridge news")
        chat.result()
        asking.gate.set()
        wait(asking.entered, "the search's first step")
        cast("threading.Thread", asking.thread).join(timeout=WAIT_S)

    assert died.is_set()
    [spawn] = calls_of(db, _WEB)
    searcher, turn = child(db, _WEB_CHANNEL, cast("int", spawn["id"]))
    n = agent_number(searcher)
    [asked] = calls_of(db, MessageParentAbility.NAME)
    assert asked["state"] == ToolCall.STARTED
    [message] = replies(db, cast("int", asked["id"]))
    assert message["content"] == _QUESTION
    assert execution(_USER, message["turn_id"]).state == TurnExecution.WORKING

    # What the next boot runs: the backfill, the sweep, then the notices.
    with patched(provider):
        _backfill_redesign_columns()
        swept = MessageProcessor(config_for(ConfigTypeEnum.USER)).turn_execution_service.sweep_orphaned()
        _reply_to_swept_delegates(swept)
        drain()
    assert provider.unused() == {}

    [asked] = calls_of(db, MessageParentAbility.NAME)
    assert asked["state"] == ToolCall.DONE
    assert cast("Agent", Agent.by_id(n)).status == Agent.FAILED
    cut_off = execution(searcher, turn)
    assert (cut_off.state, cut_off.stop_reason) == (TurnExecution.CRASHED, STOP_REASON_PROCESS_DEATH)
    # The spawning run, the run the message opened (cut off), the notice's run.
    assert message["turn_id"] == chat.turn_id
    assert execution_states(_USER, chat.turn_id) == [
        TurnExecution.COMPLETED, TurnExecution.CRASHED, TurnExecution.COMPLETED,
    ]
    [told] = replies(db, cast("int", spawn["id"]))
    assert told["content"] == CRASHED_TEXT
    chat_read = provider.read("chat")
    assert len(chat_read) == 3
    assert f"Reply from {_WEB} #{n}: {CRASHED_TEXT}" in chat_read[2]
    assert not any(_reminds(r) for r in chat_read)
