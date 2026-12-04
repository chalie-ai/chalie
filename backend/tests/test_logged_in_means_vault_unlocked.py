"""Feature tests for "logged in means the vault is unlocked".

The key that opens the vault lives only in memory, so a restart comes up
sealed while session cookies survive in SQLite. A cookie or bearer token must
stop counting the moment the vault seals, or every route answers with a vault
that cannot decrypt anything. Everything here runs the real ``create_app()``,
a real SQLite database, a real vault and real login — the only redirection is
the credentials-file path, pointed at ``tmp_path`` so no auto-login happens.
"""

import asyncio
import sqlite3
import threading
from collections.abc import Iterator
from pathlib import Path

import pytest
from flask import Flask
from flask.testing import FlaskClient
from mcp.types import CallToolResult, TextContent
from werkzeug.security import generate_password_hash

import services.vault_service as _vault_mod
from configs.channels.user import UserConfig
from configs.enums.channels import Channel
from controllers.message_processor import MessageProcessor
from cron.base import llm_provider_configured
from cron.jobs.capability_sync import CapabilitySyncJob
from cron.jobs.scheduled_items import ScheduledItemsDispatcherJob
from exceptions import VaultLockedError
from mcp_server.server import MCP_LOCKED_REPLY, create_mcp_server
from models.thread import Thread
from services.file_mapper_service import FileMapperService
from services.telemetry_service import TelemetryService
from services.vault_service import _vault_state
from tests._delegates import WAIT_S, ChannelProvider, patched, text
from tests.helpers import insert_scheduled_item

PASSWORD = "correct-horse-battery-staple"
GUARDED = "/api/providers/all"


@pytest.fixture(autouse=True)
def _reset_vault_singletons() -> Iterator[None]:
    """Drop the cached VaultService so it is rebuilt against the per-test DB."""
    _vault_state.dek = None
    _vault_mod._vault_service_instance = None
    yield
    _vault_state.dek = None
    _vault_mod._vault_service_instance = None


@pytest.fixture
def app(
    db: sqlite3.Connection, store: object, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> Flask:
    """Real app + real DB, a master account and a vault sealed as after a restart.

    A test that also needs a chat provider requests ``chat_provider`` first:
    this fixture seals the vault that one leaves unlocked."""
    from api import create_app

    monkeypatch.setattr(
        FileMapperService,
        "get_dev_credentials_path",
        classmethod(lambda cls: tmp_path / "credentials.json"),
    )
    db.execute(
        "INSERT INTO master_account (username, password_hash) VALUES (?, ?)",
        ("admin", generate_password_hash(PASSWORD)),
    )
    db.commit()
    _vault_mod.get_vault_service().initialize(PASSWORD)
    _vault_state.dek = None
    _vault_mod._vault_service_instance = None

    app = create_app()
    app.config["TESTING"] = True
    return app


def _login(client: FlaskClient) -> None:
    resp = client.post("/api/auth/login", json={"username": "admin", "password": PASSWORD})
    assert resp.status_code == 200
    assert resp.get_json()["vault_state"] == "unlocked"


@pytest.mark.unit
def test_a_live_cookie_stops_counting_once_the_vault_seals(app: Flask) -> None:
    client = app.test_client()
    _login(client)
    assert client.get(GUARDED).status_code == 200

    _vault_mod.get_vault_service().lock()

    assert client.get(GUARDED).status_code == 401
    status = client.get("/api/auth/status").get_json()
    assert status["has_session"] is False
    assert status["vault_state"] == "locked"


@pytest.mark.unit
def test_a_bearer_token_is_refused_while_the_vault_is_sealed(app: Flask) -> None:
    from services.wrapper_auth_service import WrapperAuthService

    _login(app.test_client())
    token, _ = WrapperAuthService().create_token("test-wrapper")
    bearer = {"Authorization": f"Bearer {token}"}
    # Wrapper listing is one of the routes a bearer token may call.
    assert app.test_client().get("/api/wrappers/all", headers=bearer).status_code == 200

    _vault_mod.get_vault_service().lock()

    assert app.test_client().get("/api/wrappers/all", headers=bearer).status_code == 401


@pytest.mark.unit
def test_the_heartbeat_needs_a_session_but_the_liveness_probe_does_not(app: Flask) -> None:
    anonymous = app.test_client()

    assert anonymous.get("/health").status_code == 200
    assert anonymous.post("/health", json={}).status_code == 401


@pytest.mark.unit
def test_an_anonymous_logout_cannot_seal_the_vault(app: Flask) -> None:
    owner = app.test_client()
    _login(owner)

    assert app.test_client().post("/api/auth/logout").status_code == 401
    assert _vault_mod.get_vault_service().is_unlocked()

    assert owner.post("/api/auth/logout").status_code == 200
    assert not _vault_mod.get_vault_service().is_unlocked()


def _queued(db: sqlite3.Connection) -> list[tuple[str, str, int, str]]:
    return [
        (r["channel"], r["role"], r["thread_id"], r["message"])
        for r in db.execute("SELECT channel, role, thread_id, message FROM message_queue ORDER BY id")
    ]


def _executions(db: sqlite3.Connection) -> list[tuple[str, int, str]]:
    return [
        (r["channel"], r["turn_id"], r["state"])
        for r in db.execute("SELECT channel, turn_id, state FROM turn_executions ORDER BY id")
    ]


def _join(name: str) -> None:
    [worker] = [t for t in threading.enumerate() if t.name == name]
    worker.join(WAIT_S)
    assert not worker.is_alive(), f"{name} still running after {WAIT_S:.0f}s"


@pytest.mark.unit
def test_a_schedule_that_fires_while_sealed_waits_and_runs_at_login(
    chat_provider: sqlite3.Connection, app: Flask,
) -> None:
    """A restart leaves the vault sealed. A schedule that matches then waits in
    the queue rather than opening a run with no provider key, and the owner's
    login opens it as a run on the schedule's own thread."""
    db = chat_provider
    assert not _vault_mod.get_vault_service().is_unlocked()
    TelemetryService.write({"timezone": "UTC"})
    item_id = insert_scheduled_item(db, message="Daily bloat check")
    # Labelled up front, so the first fire starts no label-writing turn of its own.
    Thread.ensure(Channel.SCHEDULE.value, item_id)
    assert Thread.set_summary(Channel.SCHEDULE.value, item_id, "Bloat check")
    db.commit()
    provider = ChannelProvider(chat=[text("Checked.")])

    with patched(provider):
        assert ScheduledItemsDispatcherJob()._run() == "fired 1 of 1 due row(s)"
        _join(f"scheduled-work-{item_id}")
        assert _queued(db) == [(Channel.SCHEDULE.value, Channel.SCHEDULE.value, item_id, "Daily bloat check")]
        assert _executions(db) == []

        _login(app.test_client())

    assert provider.unused() == {}
    assert _queued(db) == []
    assert _executions(db) == [(Channel.SCHEDULE.value, item_id, "completed")]


@pytest.mark.unit
def test_a_turn_opened_while_sealed_is_refused_before_it_writes_anything(
    chat_provider: sqlite3.Connection, app: Flask,
) -> None:
    db = chat_provider

    with pytest.raises(VaultLockedError):
        MessageProcessor.process(UserConfig(), raw_input="are you there?")

    assert _executions(db) == []
    assert db.execute("SELECT COUNT(*) FROM transcript").fetchone()[0] == 0


@pytest.mark.unit
def test_an_outside_agent_is_told_chalie_is_locked_and_nothing_opens(
    chat_provider: sqlite3.Connection, app: Flask,
) -> None:
    db = chat_provider

    result = asyncio.run(create_mcp_server().call_tool("talk_to_chalie", {
        "message": "status of the build?", "agent_name": "builder",
        "project_or_task_name": "release", "loop_in_human": False,
    }))

    assert isinstance(result, CallToolResult) and not result.is_error
    assert [b.text for b in result.content if isinstance(b, TextContent)] == [MCP_LOCKED_REPLY]
    assert _queued(db) == []
    assert _executions(db) == []


@pytest.mark.unit
def test_background_llm_work_and_capability_sync_wait_for_login(
    chat_provider: sqlite3.Connection, app: Flask,
) -> None:
    """While sealed, the cron gate shared by jobs that drive an LLM turn is
    closed even with a provider stored, and capability sync skips; a login
    opens both."""
    sync = CapabilitySyncJob()
    assert not llm_provider_configured()
    assert not sync.should_run()

    _login(app.test_client())

    assert llm_provider_configured()
    assert sync.should_run()
