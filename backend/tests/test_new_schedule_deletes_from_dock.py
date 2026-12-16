import sqlite3
import threading
from unittest.mock import patch

import pytest
from flask.testing import FlaskClient

from models.scheduled_item import ScheduledItem
from services.memory_store import MemoryStore

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]


def _join_named(prefix: str) -> None:
    for thread in [t for t in threading.enumerate() if t.name.startswith(prefix)]:
        thread.join()


# Bug reported on 2026-12-14: a new schedule could not be deleted from the Schedules dock until it first fired
def test_new_schedule_deletes_from_dock_without_firing(
    authed_client: tuple[FlaskClient, sqlite3.Connection, MemoryStore],
) -> None:
    client, db, _ = authed_client
    with patch("services.scheduler_service.embed_scheduled_item"):
        resp = client.post(
            "/api/scheduler/-1",
            json={
                "message": "say hi",
                "minute": "*",
                "hour": "*",
                "day": "*",
                "month": "*",
                "weekday": "*",
                "enabled": True,
                "channel": ScheduledItem.SCHEDULE_CHANNEL,
            },
        )
        assert resp.status_code == 201
        body = resp.get_json()
        assert isinstance(body, dict)
        result = body["result"]
        assert isinstance(result, dict)
        item_id = int(result["id"])
        _join_named("scheduler-embed")

        assert client.delete(f"/api/threads/delete/{item_id}?type=scheduled").status_code == 200

    assert db.execute("SELECT COUNT(*) FROM scheduled_items WHERE id = ?", (item_id,)).fetchone()[0] == 0