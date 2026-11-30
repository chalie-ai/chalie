"""Feature tests: only the user's own chat can ask the user a question.

The chat is offered ``question`` from the first step after planning, with no
tool search first. Every other run — a scheduled task, an outside agent's turn, a subtask,
a subagent such as a web search — is never offered it, and ``find_tools`` never
finds it for them. A call the model makes to a tool its turn does not offer is
refused as an unknown tool and runs nothing, so such a run's call to
``question`` opens no ask; on the chat, a discoverable tool runs once
``find_tools`` has loaded it.

Real turn loop, dispatcher, policy gate and socket registry on the real
database, and the real MCP server for the outside agent; the model provider is
the one stand-in, at its network boundary.
"""

from __future__ import annotations

import asyncio
import sqlite3
from pathlib import Path

import pytest
from mcp.types import CallToolResult, TextContent

from abilities.find_tools import FindToolsAbility
from abilities.make_dir import MakeDirAbility
from abilities.question import QuestionAbility
from abilities.subtask import SubtaskAbility
from abilities.web_search import WebSearchAbility
from configs.channels.scheduled import ScheduledConfig
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from mcp_server.server import create_mcp_server
from models.tool_call import ToolCall
from models.turn_execution import TurnExecution
from services.ask_user import AskUser
from tests._delegates import (
    USER,
    ChannelProvider,
    calls,
    calls_of,
    execution,
    listening,
    loads,
    patched,
    run_turn,
    text,
    tool,
)

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

_UNKNOWN = f"Unknown tool: {QuestionAbility.NAME}"
_DONE = "Done."
#: The model looks for the question tool and calls it in the same step.
_LOOK_AND_ASK = calls(
    loads(QuestionAbility.NAME),
    tool(QuestionAbility.NAME, question="Which day suits you?", answers=[{"label": "Tuesday"}, {"label": "Friday"}]),
)


def _asked_nothing(db: sqlite3.Connection, provider: ChannelProvider, route: str, frames: list[dict[str, object]]) -> None:
    """The run on *route* was never offered ``question``, its call was refused
    as an unknown tool and ran nothing, and the model read that refusal."""
    offered = provider.offered(route)
    assert offered and all(QuestionAbility.NAME not in tools for tools in offered), offered
    [call] = calls_of(db, QuestionAbility.NAME)
    assert (call["state"], call["result"]) == (ToolCall.ERROR, _UNKNOWN)
    assert _UNKNOWN in provider.read(route)[1]
    assert [f for f in frames if f.get("type") == "ask_opened"] == []
    assert AskUser.open_asks() == []
    assert provider.unused() == {}


def test_a_scheduled_task_cannot_find_or_ask_a_question(db: sqlite3.Connection) -> None:
    provider = ChannelProvider(chat=[_LOOK_AND_ASK, text(_DONE)])

    with listening() as ui, patched(provider):
        schedule = MessageProcessor.process(ScheduledConfig(), "write a status update")
        schedule.result()

    _asked_nothing(db, provider, "chat", ui.frames)
    [search] = calls_of(db, FindToolsAbility.NAME)
    assert search["state"] == ToolCall.ERROR, search["result"]
    assert execution(schedule.channel, schedule.turn_id).state == TurnExecution.COMPLETED


def test_an_outside_agent_cannot_find_or_ask_a_question(db: sqlite3.Connection) -> None:
    provider = ChannelProvider(chat=[_LOOK_AND_ASK, text(_DONE)])

    with listening() as ui, patched(provider):
        result = asyncio.run(create_mcp_server().call_tool("talk_to_chalie", {
            "message": "check the release notes", "agent_name": "atlas-reviewer",
            "project_or_task_name": "lighthouse-migration", "loop_in_human": False,
        }))

    assert isinstance(result, CallToolResult) and not result.is_error
    assert [block.text for block in result.content if isinstance(block, TextContent)] == [_DONE]
    _asked_nothing(db, provider, "chat", ui.frames)
    [search] = calls_of(db, FindToolsAbility.NAME)
    assert search["state"] == ToolCall.ERROR, search["result"]


def test_a_subtask_cannot_find_or_ask_a_question(db: sqlite3.Connection) -> None:
    provider = ChannelProvider(
        chat=[
            calls(loads(SubtaskAbility.NAME), tool(SubtaskAbility.NAME, action="start", instructions="plan the week")),
            text("Started it."),
            text("Noted."),
        ],
        subtask=[_LOOK_AND_ASK, text(_DONE)],
    )

    frames = run_turn(provider, UserConfig(), "plan my week in the background")[1]

    _asked_nothing(db, provider, "subtask", frames)
    # The chat loaded the subtask tool; the subtask's own search found nothing.
    assert [c["state"] for c in calls_of(db, FindToolsAbility.NAME)] == [ToolCall.DONE, ToolCall.ERROR]
    [started] = calls_of(db, SubtaskAbility.NAME)
    assert started["state"] == ToolCall.DONE, started["result"]


def test_a_subagent_is_never_offered_question_and_its_call_is_refused(db: sqlite3.Connection) -> None:
    provider = ChannelProvider(
        chat=[
            calls(loads(WebSearchAbility.NAME), tool(WebSearchAbility.NAME, instructions="capital of France")),
            text("Searching."),
            text("Paris."),
        ],
        web_search=[calls(tool(QuestionAbility.NAME, question="Which France?", answers=[{"label": "A"}, {"label": "B"}])), text("Paris.")],
    )

    frames = run_turn(provider, UserConfig(), "what is the capital of France?")[1]

    _asked_nothing(db, provider, "web_search", frames)
    [search] = calls_of(db, WebSearchAbility.NAME)
    assert search["state"] == ToolCall.DONE, search["result"]


def test_the_chat_is_offered_question_at_once_and_runs_another_tool_only_once_it_is_loaded(
    db: sqlite3.Connection, tmp_path: Path
) -> None:
    direct, loaded = tmp_path / "direct", tmp_path / "loaded"
    provider = ChannelProvider(chat=[
        # make_dir is discoverable but not yet loaded; email is neither offered nor discoverable.
        calls(tool(MakeDirAbility.NAME, path=str(direct)), tool("email", action="list")),
        calls(loads(MakeDirAbility.NAME), tool(MakeDirAbility.NAME, path=str(loaded))),
        text(_DONE),
    ])

    mp = run_turn(provider, UserConfig(), "make me two folders")[0]

    first = provider.offered("chat")[0]
    assert QuestionAbility.NAME in first and MakeDirAbility.NAME not in first
    refused, ran = calls_of(db, MakeDirAbility.NAME)
    assert (refused["state"], refused["result"]) == (ToolCall.ERROR, f"Unknown tool: {MakeDirAbility.NAME}")
    assert ran["state"] == ToolCall.DONE, ran["result"]
    [email] = calls_of(db, "email")
    assert (email["state"], email["result"]) == (ToolCall.ERROR, "Unknown tool: email")
    assert not direct.exists() and loaded.is_dir()
    assert provider.unused() == {}
    assert execution(USER, mp.turn_id).state == TurnExecution.COMPLETED
