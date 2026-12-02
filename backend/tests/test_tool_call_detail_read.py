"""Feature tests: what a finished tool call's record shows when read back.

The full record, result included, is read on demand by the call's id, and only
by the signed-in person. A finished ``browser`` call lists only the page its
stored result names: none, quietly, when the result names no page, even though
the call was given a url; none, with one warning naming the call, when the
stored result cannot be read.

Drives real user turns (construct inertly, ``begin()``, ``result()``) against the
real, fully migrated SQLite DB, observed through the real socket registry and
read back through the real Flask app with a real signed-in session. The only
substitution is the LLM network boundary (``services.provider_service.build_client``),
answered from one script per channel, every script used up by the end of a test.
"""

from __future__ import annotations

import logging
import sqlite3
from pathlib import Path
from typing import cast

import pytest
from flask import Flask
from flask.testing import FlaskClient

from abilities.browser import BrowserAbility
from configs.channels.user import UserConfig
from models.provider_response import ProviderResponse
from models.tool_call import ToolCall
from services.turn_serializer_service import TurnSerializerService
from tests._browser_live import signed_in, use_own_data_dir
from tests._delegates import ChannelProvider, run_turn

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider", "earlier_agents")]

_SERIALIZER_LOG = TurnSerializerService.__module__


def _says(text: str) -> ProviderResponse:
    return ProviderResponse(text=text, model="m", tool_calls=None)


@pytest.fixture
def app(db: sqlite3.Connection, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Flask:
    """The real app on the test's database, keeping its data under *tmp_path*."""
    use_own_data_dir(tmp_path, monkeypatch)
    from api import create_app  # noqa: PLC0415 — built per test, on the test's database

    built = create_app()
    built.config["TESTING"] = True
    return built


@pytest.fixture
def person(app: Flask) -> FlaskClient:
    """The signed-in person's client."""
    client, _token = signed_in(app)
    return client


def _ok(client: FlaskClient, path: str) -> dict[str, object]:
    response = client.get(path)
    assert response.status_code == 200, response.data
    return cast("dict[str, object]", cast("dict[str, object]", response.get_json())["result"])


def _row(db: sqlite3.Connection, tool_name: str) -> sqlite3.Row:
    rows: list[sqlite3.Row] = db.execute(
        "SELECT * FROM tool_calls WHERE tool_name = ? ORDER BY id", (tool_name,),
    ).fetchall()
    [row] = rows
    return row


def _serializer_warnings(caplog: pytest.LogCaptureFixture) -> list[str]:
    return [r.getMessage() for r in caplog.records if r.name == _SERIALIZER_LOG and r.levelno >= logging.WARNING]


def test_a_finished_browser_call_whose_result_names_no_page_lists_none_though_it_was_given_a_url(
    db: sqlite3.Connection, person: FlaskClient, caplog: pytest.LogCaptureFixture,
) -> None:
    provider = ChannelProvider(chat=[_says("Hello.")])
    mp, _frames = run_turn(provider, UserConfig(), "hello")
    assert provider.unused() == {}
    failed = (
        f"[{BrowserAbility.NAME}(status=error, code=browser-action-failed)]\n"
        f"The browser could not start.\n[end:{BrowserAbility.NAME}]"
    )
    mp.tool_call_service.record(
        BrowserAbility.NAME, {"action": "open", "url": "https://example.com/"}, failed, state=ToolCall.ERROR,
    )
    caplog.set_level(logging.WARNING, logger=_SERIALIZER_LOG)

    call = _ok(person, f"/api/tool-calls/{_row(db, BrowserAbility.NAME)['id']}")

    assert (call["result"], call["pages"]) == (failed, [])
    assert _serializer_warnings(caplog) == []


def test_a_browser_result_that_cannot_be_read_lists_no_page_and_warns_once_naming_the_call(
    db: sqlite3.Connection, person: FlaskClient, caplog: pytest.LogCaptureFixture,
) -> None:
    provider = ChannelProvider(chat=[_says("Hello.")])
    mp, _frames = run_turn(provider, UserConfig(), "hello")
    assert provider.unused() == {}
    unreadable = f'[{BrowserAbility.NAME}(status=success)]\n{{"ok":true}}\n[end:{BrowserAbility.NAME}]'
    mp.tool_call_service.record(BrowserAbility.NAME, {"action": "open", "url": "https://example.com/"}, unreadable)
    call_id = _row(db, BrowserAbility.NAME)["id"]
    caplog.set_level(logging.WARNING, logger=_SERIALIZER_LOG)

    call = _ok(person, f"/api/tool-calls/{call_id}")

    assert call["pages"] == []
    [warning] = _serializer_warnings(caplog)
    assert str(call_id) in warning
