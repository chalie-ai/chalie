import sqlite3
from collections.abc import Generator
from datetime import datetime
from unittest.mock import patch

import pytest

from contracts.constants.auth import MASTER_USER_ID
from services.world_state import WorldState, Signal


@pytest.mark.unit
class TestWorldStateTypedSnapshot:
    @pytest.fixture
    def ws(self, db: sqlite3.Connection) -> Generator[WorldState, None, None]:
        from services.memory_store import MemoryStore

        cold_cache = MemoryStore()
        with patch('services.memory_store.get_shared_store', return_value=cold_cache), \
             patch('services.memory_client.MemoryClientService.create_connection',
                   return_value=cold_cache):
            yield WorldState(MASTER_USER_ID)

    def test_absorb_user_message_updates_snapshot(self, ws: WorldState) -> None:
        sig = Signal(source="ws", kind="user_message", payload={"text": "hello"})
        ws.absorb(sig)
        snap = ws.snapshot()
        assert snap["last_user_message_at"] is not None
        assert isinstance(snap["last_user_message_at"], datetime)

    def test_snapshot_returns_none_for_unset_fields(self, ws: WorldState) -> None:
        snap = ws.snapshot()
        assert snap["last_user_message_at"] is None

    def test_unknown_signal_kind_silently_ignored(self, ws: WorldState) -> None:
        sig = Signal(source="future_interface", kind="mood_shift", payload={"mood": "happy"})
        ws.absorb(sig)
        snap = ws.snapshot()
        assert snap["last_user_message_at"] is None