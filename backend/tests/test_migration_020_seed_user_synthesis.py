import sqlite3

import pytest

from contracts.constants.auth import MASTER_USER_ID
from migrations import migration_020_seed_user_synthesis as mig
from migrations.runner import run_all
from models.user_synthesis import UserSynthesisRow
from services.file_mapper_service import FileMapperService

pytestmark = pytest.mark.unit


def _db_path() -> str:
    return str(FileMapperService.get_db_path())


def _seed_legacy(db: sqlite3.Connection, value: str, *, active: int = 1) -> None:
    db.execute(
        "INSERT INTO data_graph (kind, key, value, active) "
        "VALUES ('machine_state', 'user_summary', ?, ?)",
        (value, active),
    )
    db.commit()


class TestNeeded:
    def test_true_with_legacy_summary_and_empty_table(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Short portrait.")
        assert mig.needed(db) is True

    def test_false_on_fresh_db(self, db: sqlite3.Connection) -> None:
        assert mig.needed(db) is False

    def test_false_once_user_synthesis_has_rows(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Old portrait.")
        UserSynthesisRow.write(MASTER_USER_ID, "Newer portrait.")
        assert mig.needed(db) is False

    def test_false_when_legacy_row_is_inactive(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Retired portrait.", active=0)
        assert mig.needed(db) is False

    def test_false_when_legacy_summary_is_blank(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "   ")
        assert mig.needed(db) is False


class TestApply:
    def test_copies_the_summary_as_version_1(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Short portrait.")
        mig.apply(_db_path())

        row = UserSynthesisRow.latest(MASTER_USER_ID)
        assert row is not None
        assert row.version == 1 and row.content == "Short portrait."

    def test_duplicate_active_rows_resolve_to_newest(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Older duplicate.")
        _seed_legacy(db, "Newest duplicate.")
        mig.apply(_db_path())

        assert UserSynthesisRow.latest_content(MASTER_USER_ID) == "Newest duplicate."

    def test_legacy_row_stays_inert(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Short portrait.")
        mig.apply(_db_path())

        kept = [
            tuple(row) for row in db.execute(
                "SELECT value FROM data_graph WHERE kind='machine_state' AND key='user_summary'"
            )
        ]
        assert kept == [("Short portrait.",)]


class TestIdempotence:
    def test_apply_twice_seeds_once(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Short portrait.")
        mig.apply(_db_path())
        assert mig.needed(db) is False
        mig.apply(_db_path())

        rows = [
            tuple(row) for row in db.execute("SELECT version, content FROM user_synthesis")
        ]
        assert rows == [(1, "Short portrait.")]


class TestRunnerIntegration:
    def test_runner_applies_and_ledgers_the_step(self, db: sqlite3.Connection) -> None:
        _seed_legacy(db, "Short portrait.")
        run_all(_db_path())

        outcome = db.execute(
            "SELECT outcome FROM schema_migrations WHERE key = 'user-synthesis-seed-v1'"
        ).fetchone()
        assert outcome is not None and outcome[0] == "applied"
        assert UserSynthesisRow.latest_content(MASTER_USER_ID) == "Short portrait."

    def test_runner_noops_on_fresh_db(self, db: sqlite3.Connection) -> None:
        run_all(_db_path())
        outcome = db.execute(
            "SELECT outcome FROM schema_migrations WHERE key = 'user-synthesis-seed-v1'"
        ).fetchone()
        assert outcome is not None and outcome[0] == "noop"
