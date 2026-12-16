import sqlite3

import pytest
from flask.testing import FlaskClient

from services.memory_store import MemoryStore
from tests.helpers import create_schedule

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]


# Bug reported on 2026-12-14: a new schedule could not be deleted from the Schedules dock until it first fired
def test_new_schedule_deletes_from_dock_without_firing(
    authed_client: tuple[FlaskClient, sqlite3.Connection, MemoryStore],
) -> None:
    client, db, _ = authed_client
    item_id = create_schedule(client)

    assert client.delete(f"/api/threads/delete/{item_id}?type=scheduled").status_code == 200

    assert db.execute("SELECT COUNT(*) FROM scheduled_items WHERE id = ?", (item_id,)).fetchone()[0] == 0
