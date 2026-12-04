"""Feature test: the ``agents`` table, and the boot sweep that ends a stranded row.

Every subagent spawned is one ``agents`` row, numbered by it; the row's
``agent_id`` is the number the model knows the subagent by, never its turn id.
A row whose spawn was recorded but whose turn never wrote anything is ended
``failed`` by the next boot. The table arrives on boot, with its guards, for an
install that predates it, and a fresh install records that migration as not
needed.

Drives the real boot sweep and the real migration runner against the real,
fully-migrated SQLite DB; no model is called. Every test starts past
``EARLIER_AGENTS`` ended agents, so an agent's number and its turn id always
differ.
"""

import sqlite3
from typing import cast

import pytest
from flask.testing import FlaskClient

from abilities.web_search import WebSearchAbility
from configs.channels import config_for
from configs.enums.channels import Channel
from configs.enums.config_type import ConfigTypeEnum
from controllers.message_processor import MessageProcessor
from migrations.runner import run_all
from models.agent import Agent
from models.transcript import Transcript
from services.agent_service import AgentService
from services.database import Database
from services.file_mapper_service import FileMapperService
from services.wrapper_auth_service import WrapperAuthService
from tests._delegates import EARLIER_AGENTS, USER, listening

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider", "earlier_agents")]

_Client = tuple[FlaskClient, sqlite3.Connection, object]

_INSTRUCTIONS = "find the capital of France"
_SUMMARY = "Finding the capital of France"
_LISTING = "/api/agents/all"


def _running_now() -> list[dict[str, object]]:
    """Every agent still running, oldest first, as a caller draws it."""
    return [AgentService.view(agent) for agent in Agent.running()]


def _stored(agent: dict[str, object]) -> dict[str, object]:
    """*agent* as its ``agents`` row holds it — without the channel and
    summary a caller draws it with."""
    return {k: v for k, v in agent.items() if k not in ("channel", "summary")}


def _row(db: sqlite3.Connection, agent_id: int) -> sqlite3.Row:
    row = db.execute("SELECT * FROM agents WHERE agent_id = ?", (agent_id,)).fetchone()
    assert row is not None, f"no agents row for agent {agent_id}"
    return cast("sqlite3.Row", row)


def _running(
    agent_id: int, name: str, turn_id: int, *, by: str, in_turn: int, context: int | None,
    prompt: str = _INSTRUCTIONS, summary: str = _SUMMARY,
) -> dict[str, object]:
    """One running agent exactly as a caller draws it — *context* being the id of its spawning turn's input row."""
    return {
        "agent_id": agent_id, "spawned_by_channel": by, "spawned_in_turn": in_turn, "type": name,
        "prompt": prompt, "status": "running", "response_id": None, "turn_id": turn_id,
        "context_id": context, "channel": Channel.for_agent(name, agent_id), "summary": summary,
    }


def test_boot_ends_failed_an_agent_left_running_with_no_turn_to_sweep(authed_client: _Client) -> None:
    """A spawn recorded its agent, but the process died before the agent's
    turn wrote a row the sweep could close. The next boot still ends that
    agent ``failed``, and nothing is running."""
    _client, db, _store = authed_client
    with Database.transaction():
        stranded = Agent(
            type=WebSearchAbility.NAME, prompt=_INSTRUCTIONS, spawned_by_channel=USER, spawned_in_turn=1, turn_id=1,
            context_id=None,
        ).insert()
    assert stranded.agent_id == EARLIER_AGENTS + 1
    assert db.execute("SELECT COUNT(*) FROM turn_executions WHERE ended_at IS NULL").fetchone()[0] == 0
    running = _running(stranded.agent_id, WebSearchAbility.NAME, 1, by=USER, in_turn=1, context=None, summary="")
    assert _running_now() == [running]

    with listening() as listener:
        swept = MessageProcessor(config_for(ConfigTypeEnum.USER)).turn_execution_service.sweep_orphaned()

    assert swept == []
    failed = {**running, "status": "failed"}
    assert dict(_row(db, stranded.agent_id)) == _stored(failed)
    assert _running_now() == []
    assert [f for f in listener.frames if f.get("type") == "agent_changed"] == [
        {"type": "agent_changed", "agent": failed},
    ]


def _spawned(prompt: str, status: str = Agent.RUNNING, *, replied: bool = True) -> Agent:
    """One agent the chat spawned, recorded with *status*; an ended one ended
    just now — on a reply of its own when *replied*, so it is not archived, or
    on none, which archives it."""
    with Database.transaction():
        agent = Agent(
            type=WebSearchAbility.NAME, prompt=prompt, spawned_by_channel=USER, spawned_in_turn=1, turn_id=1,
            context_id=None,
        ).insert()
        if status != Agent.RUNNING:
            reply = Transcript(
                channel=agent.channel, role="assistant", content="Paris.", turn_id=agent.turn_id,
                settled=1, xml_migrated=1, deliberation_score=0.0,
            ).save() if replied else None
            assert Agent.end(agent.agent_id, agent.turn_id, status, cast("int", reply.id) if reply is not None else None)
    return agent


def test_the_listing_pages_the_running_and_waiting_agents_oldest_first(authed_client: _Client) -> None:
    """Three agents are live (two running, one waiting on its caller); one
    already ended, and one waits on a reply row that is gone, so it is
    archived. Two to a page, the first page holds the two oldest live agents
    and the second the newest; the ended and the archived one are never
    listed, and each page counts only the three live ones."""
    client, _db, _store = authed_client
    tasks = ("find the capital of France", "find the capital of Spain", "find the capital of Italy")
    first_live = _spawned(tasks[0])
    _spawned("find the capital of Peru", Agent.DONE)
    _spawned(tasks[1], Agent.WAITING)
    _spawned("find the capital of Chile", Agent.WAITING, replied=False)
    _spawned(tasks[2])

    first = client.get(f"{_LISTING}?page=1&limit=2")
    second = client.get(f"{_LISTING}?page=2&limit=2")

    assert first.status_code == 200, first.data
    assert second.status_code == 200, second.data
    first_body = cast("dict[str, object]", first.get_json())
    second_body = cast("dict[str, object]", second.get_json())
    rows = cast("list[dict[str, object]]", first_body["result"]) + cast("list[dict[str, object]]", second_body["result"])
    assert [r["agent_id"] for r in rows] == [first_live.agent_id, first_live.agent_id + 2, first_live.agent_id + 4]
    assert [r["prompt"] for r in rows] == list(tasks)
    assert [r["status"] for r in rows] == ["running", "waiting", "running"]
    assert rows[1]["response_id"] is not None
    assert rows[0] == _running(first_live.agent_id, WebSearchAbility.NAME, 1, by=USER, in_turn=1, context=None,
                               prompt=tasks[0], summary="")
    assert first_body["pagination"] == {"page": 1, "limit": 2, "total": 3}
    assert second_body["pagination"] == {"page": 2, "limit": 2, "total": 3}


def test_the_listing_refuses_a_bearer_token_and_a_caller_with_no_session(db: sqlite3.Connection) -> None:
    """The listing serves the person's page only: a valid bearer token is
    refused with the cookie-only error, and no credentials at all is the
    usual sign-in refusal."""
    from api import create_app

    app = create_app()
    app.config["TESTING"] = True
    client = app.test_client()
    raw_token, _wrapper_id = WrapperAuthService().create_token(name="an outside agent")

    bearer = client.get(_LISTING, headers={"Authorization": f"Bearer {raw_token}"})
    nobody = client.get(_LISTING)

    assert bearer.status_code == 403
    assert bearer.get_json() == {"success": False, "result": [], "error": "This action requires cookie session auth"}
    assert nobody.status_code == 401
    assert nobody.get_json() == {"error": "Authentication required"}


def _migration_outcome(db: sqlite3.Connection) -> object:
    row = db.execute("SELECT outcome FROM schema_migrations WHERE key = 'agents-table-v1'").fetchone()
    return None if row is None else row[0]


def test_an_install_without_the_agents_table_gets_it_on_boot(db: sqlite3.Connection) -> None:
    """A database provisioned before agents were recorded has no ``agents``;
    the boot migration creates it with its guards — only the four statuses,
    numbers never reused, a turn id shared by many rows (every agent's own
    channel opens on turn 1), and an answer that is deleted leaves its agent
    without one."""
    db.execute("DROP TABLE agents")
    db.commit()
    run_all(str(FileMapperService.get_db_path()))

    assert _migration_outcome(db) == "applied"
    answer_id = db.execute("INSERT INTO transcript (channel, role, content) VALUES ('user', 'assistant', 'hi')").lastrowid
    insert = (
        "INSERT INTO agents (spawned_by_channel, spawned_in_turn, type, prompt, turn_id, status, response_id) "
        "VALUES ('user', 1, 'web_search', 'p', ?, ?, ?)"
    )
    first = db.execute(insert, (1, "done", answer_id)).lastrowid
    reused = db.execute(insert, (1, "running", None)).lastrowid
    assert reused == cast("int", first) + 1
    db.execute("DELETE FROM agents WHERE agent_id = ?", (reused,))
    with pytest.raises(sqlite3.IntegrityError):
        db.execute(insert, (2, "finished", None))
    db.execute("DELETE FROM agents WHERE agent_id = ?", (first,))
    second = db.execute(insert, (3, "done", answer_id)).lastrowid
    assert second == cast("int", first) + 2
    db.execute("DELETE FROM transcript WHERE id = ?", (answer_id,))
    assert tuple(db.execute("SELECT status, response_id FROM agents WHERE agent_id = ?", (second,)).fetchone()) == (
        "done", None,
    )


def test_a_fresh_install_records_the_agents_migration_as_not_needed(db: sqlite3.Connection) -> None:
    run_all(str(FileMapperService.get_db_path()))
    assert _migration_outcome(db) == "noop"
