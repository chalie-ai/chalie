import sqlite3
from collections.abc import Generator, Iterator
from contextlib import contextmanager
from datetime import datetime, timedelta
from typing import cast
from unittest.mock import patch

import pytest

from contracts.constants.auth import MASTER_USER_ID
from cron.base import IdleGatedJob
from services.memory_store import MemoryStore
from services.time_utils import utc_now
from services.world_state import WorldState, Signal


@contextmanager
def _simulated_restart() -> Generator[WorldState, None, None]:
    cold_cache = MemoryStore()
    with patch('services.memory_store.get_shared_store', return_value=cold_cache), \
         patch('services.memory_client.MemoryClientService.create_connection',
               return_value=cold_cache):
        yield WorldState(MASTER_USER_ID)


@pytest.fixture
def warm_store() -> Iterator[MemoryStore]:
    _store = MemoryStore()
    with patch('services.memory_store.get_shared_store', return_value=_store), \
         patch('services.memory_client.MemoryClientService.create_connection',
               return_value=_store):
        yield _store


@pytest.mark.integration
class TestWorldStateDurabilityAcrossRestart:
    """The user-message timestamp must outlive a process restart via the DB."""

    def test_user_message_timestamp_survives_restart(self, db: sqlite3.Connection, warm_store: MemoryStore) -> None:
        when = utc_now() - timedelta(minutes=2)
        WorldState(MASTER_USER_ID).absorb(
            Signal(source="http_chat", kind="user_message",
                   payload={"text": "remember this"}, received_at=when)
        )

        with _simulated_restart() as restarted:
            survived = cast("datetime | None", restarted.snapshot()["last_user_message_at"])

        assert survived is not None, (
            "last_user_message_at did not survive the restart — it must be "
            "persisted durably (data_graph kind='machine_state'), not memory-only."
        )
        assert abs((survived - when).total_seconds()) < 1.0

    def test_durable_value_is_read_from_storage_not_a_live_dict(self, db: sqlite3.Connection, warm_store: MemoryStore) -> None:
        when = utc_now() - timedelta(minutes=1)
        writer = WorldState(MASTER_USER_ID)
        writer.absorb(
            Signal(source="http_chat", kind="user_message",
                   payload={"text": "hi"}, received_at=when)
        )

        with _simulated_restart() as restarted:
            assert restarted is not writer
            survived = cast("datetime | None", restarted.snapshot()["last_user_message_at"])

        assert survived is not None
        assert abs((survived - when).total_seconds()) < 1.0

    def test_latest_user_message_wins_after_restart(self, db: sqlite3.Connection, warm_store: MemoryStore) -> None:
        old = utc_now() - timedelta(hours=3)
        recent = utc_now() - timedelta(minutes=3)
        ws = WorldState(MASTER_USER_ID)
        ws.absorb(Signal(source="http_chat", kind="user_message",
                         payload={"text": "first"}, received_at=old))
        ws.absorb(Signal(source="http_chat", kind="user_message",
                         payload={"text": "second"}, received_at=recent))

        with _simulated_restart() as restarted:
            survived = cast("datetime | None", restarted.snapshot()["last_user_message_at"])

        assert survived is not None
        assert abs((survived - recent).total_seconds()) < 1.0, (
            "durable read should reflect the latest user message, not an "
            "earlier one."
        )


@pytest.mark.integration
class TestIdleGateDeStarvationAfterRestart:
    """The real idle-gated cron job must see the hydrated timestamp post-restart."""

    class _GateProbe(IdleGatedJob):
        """A minimal concrete idle-gated job — the base gates run unchanged."""

        name = "test_idle_gate_probe"

    def test_idle_user_message_lets_gate_run_after_restart(self, db: sqlite3.Connection, warm_store: MemoryStore) -> None:
        WorldState(MASTER_USER_ID).absorb(
            Signal(source="http_chat", kind="user_message",
                   payload={"text": "talked a while ago"},
                   received_at=utc_now() - timedelta(minutes=45))
        )

        with _simulated_restart():
            job = self._GateProbe()
            assert job._get_last_fired().load() is None
            may_run = job._is_idle() and job._interval_elapsed()

        assert may_run, (
            "an idle (45-min-old) hydrated user message must not trip the "
            "user-active gate; the job must be allowed to run."
        )
