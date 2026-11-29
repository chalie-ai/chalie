"""Migration 025 — replace ``queued_messages`` with the ``message_queue`` table.

One row per (channel, role, thread_id): every message a person or an agent
sends waits here while its lane is busy; a second message from the same
sender into the same lane is appended to the waiting one. Databases
provisioned before the table existed still hold ``queued_messages`` — their
rows move over (role ``'queued:<id>'`` on the main lane) and the legacy table
is dropped. Fresh installs get the table from ``schema.sql``.

Idempotent — needed() keys on the legacy table's presence, so fresh installs
and re-runs are no-ops.

Usage: ``python backend/migrations/migration_025_message_queue.py``
"""

import os
import sqlite3
import sys

# Add backend/ to sys.path so services.* imports resolve when invoked standalone.
_BACKEND_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if _BACKEND_DIR not in sys.path:
    sys.path.insert(0, _BACKEND_DIR)

from migrations.connection import connect  # noqa: E402
from services.file_mapper_service import FileMapperService  # noqa: E402

_CREATE = """
CREATE TABLE IF NOT EXISTS message_queue (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    channel      TEXT    NOT NULL,
    role         TEXT    NOT NULL,
    thread_id    INTEGER NOT NULL DEFAULT 0,
    message      TEXT    NOT NULL,
    files        TEXT,
    tool_call_id INTEGER,
    origin       TEXT,
    response_id  INTEGER,
    hidden       INTEGER NOT NULL DEFAULT 0,
    time         TEXT    NOT NULL DEFAULT (datetime('now'))
)
"""

_INDEX = "CREATE UNIQUE INDEX IF NOT EXISTS idx_message_queue_key ON message_queue(channel, role, thread_id)"

_MIGRATE = """
INSERT INTO message_queue (channel, role, thread_id, message, tool_call_id, origin, response_id, time)
SELECT channel, 'queued:' || id, 0, text, tool_call_id, origin, response_id, created_at
FROM queued_messages
"""


def needed(conn: sqlite3.Connection) -> bool:
    """The legacy ``queued_messages`` table still present? Only databases
    predating ``message_queue`` carry the gap — fresh installs answer False."""
    row = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'queued_messages'"
    ).fetchone()
    return row is not None


def apply(db_path: str) -> None:
    """Create ``message_queue`` + its unique index, move the legacy rows over,
    and drop ``queued_messages``. No-op when the legacy table is already gone."""
    conn = connect(db_path)
    try:
        if needed(conn):
            conn.execute(_CREATE)
            conn.execute(_INDEX)
            conn.execute(_MIGRATE)
            conn.execute("DROP TABLE queued_messages")
            conn.commit()
            print(f"[migration_025] created message_queue, dropped queued_messages ({db_path})")
        else:
            print(f"[migration_025] message_queue already present — no-op ({db_path})")
    finally:
        conn.close()


if __name__ == "__main__":
    apply(str(FileMapperService.get_db_path()))
