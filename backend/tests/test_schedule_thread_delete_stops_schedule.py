import sqlite3
import threading
from datetime import timedelta
from unittest.mock import patch

import pytest
from flask.testing import FlaskClient

from cron.jobs.scheduled_items import ScheduledItemsDispatcherJob
from models.provider_response import ProviderResponse
from models.scheduled_item import ScheduledItem
from models.thread import Thread
from services.memory_store import MemoryStore
from services.time_utils import utc_now
from tests.helpers import drain_background_turns

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]


class _Provider:
    def get_context_limit(self) -> int:
        return 131_072

    def send(self, dto: object) -> ProviderResponse:
        return ProviderResponse(text="Hi!", model="m", tool_calls=None, tokens_input=None)


def _join_named(prefix: str) -> None:
    for thread in [t for t in threading.enumerate() if t.name.startswith(prefix)]:
        thread.join()


# Bug reported on 2026-12-14: deleting a schedule's thread left the schedule running, so it respawned
def test_deleting_a_schedules_thread_stops_the_schedule(
    authed_client: tuple[FlaskClient, sqlite3.Connection, MemoryStore],
    monkeypatch: pytest.MonkeyPatch,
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

        with patch("services.provider_service.build_client", return_value=_Provider()):
            job = ScheduledItemsDispatcherJob()
            job._run()
            _join_named("scheduled-work-")
            drain_background_turns()
            assert Thread.of(ScheduledItem.SCHEDULE_CHANNEL, item_id) is not None

            assert client.delete(f"/api/threads/delete/{item_id}?type=scheduled").status_code == 200

            monkeypatch.setattr("cron.jobs.scheduled_items.utc_now", lambda: utc_now() + timedelta(seconds=61))
            job._run()
            _join_named("scheduled-work-")
            drain_background_turns()

    assert db.execute("SELECT COUNT(*) FROM scheduled_items WHERE id = ?", (item_id,)).fetchone()[0] == 0
    assert Thread.of(ScheduledItem.SCHEDULE_CHANNEL, item_id) is None