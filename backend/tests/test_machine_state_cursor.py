import sqlite3

import pytest

from contracts.constants.auth import MASTER_USER_ID
from models.machine_state import MachineStateRow

pytestmark = pytest.mark.integration


def _seed(db: sqlite3.Connection, key: str, value: str, *, active: int = 1, deleted: bool = False) -> int:
    db.execute(
        "INSERT INTO data_graph (kind, key, value, active, deleted_at) "
        "VALUES ('machine_state', ?, ?, ?, ?)",
        (key, value, active, "2025-01-01T00:00:00" if deleted else None),
    )
    return int(db.execute("SELECT last_insert_rowid()").fetchone()[0])


def test_newest_active_row_wins(db: sqlite3.Connection) -> None:
    _seed(db, "memory_hygiene:turn_id", "100")
    _seed(db, "memory_hygiene:turn_id", "250")
    db.commit()

    row = MachineStateRow.newest_active_by_key(MASTER_USER_ID, "memory_hygiene:turn_id")

    assert row is not None
    assert row.value == "250"


def test_deleted_and_inactive_rows_excluded(db: sqlite3.Connection) -> None:
    _seed(db, "memory_hygiene:turn_id", "5", deleted=True)
    _seed(db, "memory_hygiene:turn_id", "9", active=0)
    db.commit()

    assert MachineStateRow.newest_active_by_key(MASTER_USER_ID, "memory_hygiene:turn_id") is None


def test_missing_key_returns_none(db: sqlite3.Connection) -> None:
    assert MachineStateRow.newest_active_by_key(MASTER_USER_ID, "never_written") is None
