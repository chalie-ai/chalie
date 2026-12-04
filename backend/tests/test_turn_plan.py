"""Feature tests: the ``plan_tasks`` table reaches every install.

A database provisioned before plans existed gets the table, with its guards,
from the boot migration; a fresh install records that migration as not needed.
These run the real migration runner against the real migrated SQLite database.
"""

import sqlite3

import pytest

from migrations.runner import run_all
from services.file_mapper_service import FileMapperService

pytestmark = pytest.mark.unit

_MIGRATION_KEY = "plan-tasks-table-v1"


def _outcome(db: sqlite3.Connection) -> object:
    row = db.execute("SELECT outcome FROM schema_migrations WHERE key = ?", (_MIGRATION_KEY,)).fetchone()
    return None if row is None else row[0]


def test_an_install_without_the_plan_table_gets_it_on_boot(db: sqlite3.Connection) -> None:
    """A database provisioned before plans existed has no ``plan_tasks``; the
    boot migration creates it with its guards — one task per number on a
    message, and only the four statuses."""
    db.execute("DROP TABLE plan_tasks")
    db.commit()
    run_all(str(FileMapperService.get_db_path()))

    assert _outcome(db) == "applied"
    message_id = db.execute(
        "INSERT INTO transcript (channel, role, content) VALUES ('user', 'user', 'hi')"
    ).lastrowid
    insert = "INSERT INTO plan_tasks (transcript_id, position, title, task, status) VALUES (?, ?, 't', 'k', ?)"
    db.execute(insert, (message_id, 1, "todo"))
    with pytest.raises(sqlite3.IntegrityError):
        db.execute(insert, (message_id, 1, "todo"))
    with pytest.raises(sqlite3.IntegrityError):
        db.execute(insert, (message_id, 2, "finished"))


def test_a_fresh_install_records_the_plan_migration_as_not_needed(db: sqlite3.Connection) -> None:
    run_all(str(FileMapperService.get_db_path()))
    assert _outcome(db) == "noop"
