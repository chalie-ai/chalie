"""Feature test: what the chat is told when the person stops a subagent it spawned.

A chat turn starts a ``web_search`` subagent and is handed its number at once;
the run works on its own channel beside the finished chat turn. Two ways that
run ends, and the chat hears of them differently:

* The person stops it from its own panel — the real
  ``DELETE /api/threads/<turn_id>?channel=<the run's own channel>``. That stop
  carries no stop reason, so the run's end is a user stop: exactly one row lands
  in the chat thread that spawned it, its content exactly
  :data:`~abilities._delegate.USER_STOPPED_TEXT` — the notice that forbids
  retrying or re-delegating what the person chose to stop — linked to the call
  that started the run, and the run's ``agents`` row ended cancelled.
* The chat stops that same run itself, with its ``stop_subagent`` call. That
  stamps :data:`~services.turn_execution_service.STOP_REASON_PARENT_STOPPED`,
  which is the one ending :func:`~abilities._delegate.reply_to_caller` answers
  with nothing: the caller asked for the stop, so nothing comes back to it.

Drives the real delegate path (a chat turn spawning through
``WebSearchAbility``, whose child turn runs on a channel of its own), the real
Flask stop route (``authed_client``: real blueprints, real SQLite, real
``TurnExecutionService``) and the real end-of-turn reply hook that the doomed
run's own thread runs. The only substitution is the LLM network boundary
(``services.provider_service.build_client``), answered per channel by the shared
:class:`tests._delegates.ChannelProvider`; the run's provider call is held on a
gate so both stops land while it is verifiably mid-call.
"""

from __future__ import annotations

import sqlite3

import pytest
from flask.testing import FlaskClient

from abilities._delegate import USER_STOPPED_TEXT
from abilities.stop_subagent import StopSubagentAbility
from abilities.subtask import SubtaskAbility
from abilities.web_search import WebSearchAbility
from configs.channels.user import UserConfig
from configs.enums.channels import Channel
from models.agent import Agent
from models.turn_execution import TurnExecution
from services.turn_execution_service import STOP_REASON_PARENT_STOPPED
from tests._delegates import (
    EARLIER_AGENTS,
    USER,
    ChannelProvider,
    Held,
    agent_number,
    assistant_texts,
    begin,
    calls,
    calls_of,
    child,
    delegate_channel,
    execution,
    linked_rows,
    loads,
    patched,
    replies,
    text,
    tool,
    wait,
)

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider", "earlier_agents")]

#: The bare channel of the ``web_search`` subagent kind: the one run these tests
#: spawn runs as turn 1 of its own channel under it.
_SEARCH_KIND = delegate_channel(WebSearchAbility.NAME)
#: The number that run carries. ``earlier_agents`` records
#: :data:`tests._delegates.EARLIER_AGENTS` subagents that ended before the test,
#: so the chat's spawn is the next one. Test 2 scripts this number as its
#: ``stop_subagent`` argument, so the assertion on the run's own number is what
#: proves the stop named the run the chat spawned.
_AGENT_ID = EARLIER_AGENTS + 1
_INSTRUCTIONS = "find out what happened to the bridge"
_RAW_INPUT = "what happened to the bridge?"
_STARTED = "I have started a search for it."
_NEVER_ANSWERED = "the synthesis the stopped run never sends"


def _call(call_id: str, call: dict[str, object]) -> dict[str, object]:
    """One scripted call of the chat's turn, under the provider-side *call_id*
    it is answered by: the harness's :func:`~tests._delegates.tool` and
    :func:`~tests._delegates.loads` shape a provider call, and
    :meth:`controllers.message_processor.MessageProcessor._dispatch_tools`
    records each call's answer against its id."""
    return {**call, "id": call_id}


def test_the_person_stopping_a_subagent_replies_to_the_chat_with_the_no_retry_notice(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """The chat's turn has ended and its run is mid-provider-call when the
    person stops that run by its own channel: the route stamps its turn cancelled
    with no stop reason and its ``agents`` row cancelled. Once the run's doomed
    call is let go, its turn ends and answers its caller with the one notice —
    a row of the chat thread that spawned it, word for word
    :data:`USER_STOPPED_TEXT`, carrying the id of the call that started the run —
    which that thread then answers."""
    client, db, _store = authed_client
    run = Held(text(_NEVER_ANSWERED))
    provider = ChannelProvider(
        chat=[
            calls(
                _call("loaded", loads(WebSearchAbility.NAME)),
                _call("spawned", tool(WebSearchAbility.NAME, instructions=_INSTRUCTIONS)),
            ),
            text(_STARTED),
            text("Understood — I won't run it again."),
        ],
        web_search=[run],
    )

    with patched(provider):
        parent = begin(UserConfig(), _RAW_INPUT)
        parent.result()
        wait(run.entered, "the run's own turn to reach the provider")

        [call] = calls_of(db, WebSearchAbility.NAME)
        channel, turn_id = child(db, _SEARCH_KIND, call["id"])
        assert agent_number(channel) == _AGENT_ID

        stopped = client.delete(f"/api/threads/{turn_id}?channel={channel}")
        assert stopped.status_code == 200, stopped.data
        assert (stopped.get_json() or {})["result"]["cancelled"] is True
        run.gate.set()

    assert run.opened and provider.unused() == {}
    ended = execution(channel, turn_id)
    assert (ended.state, ended.stop_reason) == (TurnExecution.CANCELLED, None)
    agent = Agent.by_id(_AGENT_ID)
    assert agent is not None and agent.status == Agent.CANCELLED

    [reply] = replies(db, call["id"])
    assert reply["content"] == USER_STOPPED_TEXT
    assert reply["turn_id"] == parent.turn_id, "the notice left the thread that spawned the run"
    [linked] = linked_rows(db, USER)
    assert (linked["role"], linked["tool_call_id"], linked["content"]) == (
        "user", str(call["id"]), USER_STOPPED_TEXT,
    )
    assert assistant_texts(db, USER, parent.turn_id)[-1] == "Understood — I won't run it again."


def test_a_stopped_subtask_still_reads_back_the_task_it_was_handed(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """A subtask runs on the person's own chat config, so the task its caller
    handed over is stored as a plain ``user`` row — the very shape a cancel
    trims from a chat turn as a message nobody answered. Stopped by the person
    mid-call, the run's own transcript still reads back that task as a stopped
    run: a stop hands nothing back to type again, so nothing of the run is
    hidden, and its transcript has its task to show beside the stop."""
    client, db, _store = authed_client
    run = Held(text(_NEVER_ANSWERED))
    provider = ChannelProvider(
        chat=[
            calls(
                _call("loaded", loads(SubtaskAbility.NAME)),
                _call("spawned", tool(SubtaskAbility.NAME, action="start", instructions=_INSTRUCTIONS)),
            ),
            text(_STARTED),
            text("Understood — I won't run it again."),
        ],
        subtask=[run],
    )

    with patched(provider):
        parent = begin(UserConfig(), _RAW_INPUT)
        parent.result()
        wait(run.entered, "the subtask's own turn to reach the provider")

        [call] = calls_of(db, SubtaskAbility.NAME)
        channel, turn_id = child(db, Channel.DELEGATE_SUBTASK.value, call["id"])
        stopped = client.delete(f"/api/threads/{turn_id}?channel={channel}")
        assert stopped.status_code == 200, stopped.data
        run.gate.set()

    assert run.opened and provider.unused() == {}
    assert execution(channel, turn_id).state == TurnExecution.CANCELLED

    read = client.get(f"/api/threads/{turn_id}?channel={channel}")
    assert read.status_code == 200, read.data
    block = (read.get_json() or {})["result"]
    assert (block["cancelled"], block["working"]) == (True, False)
    assert [(m["role"], m["content"]) for m in block["messages"]] == [("user", _INSTRUCTIONS)]


def test_the_chat_stopping_its_own_subagent_is_replied_to_nothing(
    db: sqlite3.Connection,
) -> None:
    """The chat stops the run it started with its own ``stop_subagent`` call:
    that stamps the run's turn cancelled as stopped by its caller, and its
    ``agents`` row cancelled. Once its doomed call is let go the turn ends and
    sends nothing back — no row on the chat's channel carries the spawning
    call, and the chat's turn simply ends on its own answer."""
    run = Held(text(_NEVER_ANSWERED))
    # The chat's second step is the stop, held until the run is verifiably
    # mid-call, so the stop lands on a working run and not on one that never
    # opened its turn.
    stopping = Held(calls(_call("stopped", tool(StopSubagentAbility.NAME, agent_id=_AGENT_ID))))
    provider = ChannelProvider(
        chat=[
            calls(
                _call("loaded", loads(WebSearchAbility.NAME, StopSubagentAbility.NAME)),
                _call("spawned", tool(WebSearchAbility.NAME, instructions=_INSTRUCTIONS)),
            ),
            stopping,
            text(_STARTED),
        ],
        web_search=[run],
    )

    with patched(provider):
        parent = begin(UserConfig(), _RAW_INPUT)
        wait(run.entered, "the run's own turn to reach the provider")
        stopping.gate.set()
        parent.result()
        run.gate.set()

    assert run.opened and stopping.opened and provider.unused() == {}
    [call] = calls_of(db, WebSearchAbility.NAME)
    channel, turn_id = child(db, _SEARCH_KIND, call["id"])
    assert agent_number(channel) == _AGENT_ID
    assert f"Subagent {WebSearchAbility.NAME} #{_AGENT_ID} stopped." in calls_of(
        db, StopSubagentAbility.NAME,
    )[0]["result"]

    ended = execution(channel, turn_id)
    assert (ended.state, ended.stop_reason) == (TurnExecution.CANCELLED, STOP_REASON_PARENT_STOPPED)
    agent = Agent.by_id(_AGENT_ID)
    assert agent is not None and agent.status == Agent.CANCELLED

    assert replies(db, call["id"]) == []
    assert linked_rows(db, USER) == []
    assert assistant_texts(db, USER, parent.turn_id)[-1] == _STARTED
