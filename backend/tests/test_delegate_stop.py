"""Feature test: stopping a typed turn, and what the screen is told.

Stopping a typed turn (chat, scheduled) sends one cancelled frame addressed by
its type, and a stopped row whose type no longer resolves is reported loudly
without a frame sent under a guessed address.

Drives the real Flask stop route against the real, fully-migrated SQLite DB,
observing frames through the REAL socket registry. No model is called.
"""

import sqlite3

import pytest
from flask.testing import FlaskClient

from configs.channels import config_for
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from models.turn_execution import TurnExecution
from services.turn_execution_service import TurnExecutionService
from tests._delegates import listening, watching_warnings

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]


@pytest.mark.parametrize("config_type", ["user", "scheduled"])
def test_stopping_a_typed_turn_broadcasts_as_that_turn_always_did(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object], config_type: str,
) -> None:
    """A chat or scheduled turn's stop sends one cancelled frame addressed by its
    type, so the surface showing that thread sees it end."""
    client, _db, _store = authed_client
    config = config_for(config_type)
    assert MessageProcessor(config, 5).turn_execution_service.open() is not None

    with listening() as listener:
        response = client.delete(f"/api/threads/5?type={config_type}")

    assert (response.get_json() or {})["result"]["cancelled"] is True
    stopped = TurnExecution.latest(config.channel, 5)
    assert stopped is not None and stopped.state == TurnExecution.CANCELLED
    assert [(f["type"], f["turn_id"], f["state"]) for f in listener.frames] == [
        (config_type, 5, TurnExecution.CANCELLED),
    ]


def test_stopping_a_turn_whose_type_no_longer_resolves_warns_and_sends_no_frame(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """A running row left with a type no config answers to any more (written by
    an older build) is still stopped — but which surface it belongs to cannot be
    worked out, so no frame goes out under a guessed address and the gap is
    reported with a warning instead of failing the stop."""
    client, db, _store = authed_client
    assert MessageProcessor(UserConfig(), 5).turn_execution_service.open() is not None
    db.execute("UPDATE turn_executions SET type = 'retired' WHERE channel = ? AND turn_id = 5", (UserConfig().channel,))
    db.commit()

    with watching_warnings(source_name=TurnExecutionService.__module__) as watch, listening() as listener:
        response = client.delete("/api/threads/5")

    assert response.status_code == 200
    assert (response.get_json() or {})["result"]["cancelled"] is True
    stopped = TurnExecution.latest(UserConfig().channel, 5)
    assert stopped is not None and stopped.state == TurnExecution.CANCELLED
    assert listener.frames == []
    assert len(watch.records) == 1
