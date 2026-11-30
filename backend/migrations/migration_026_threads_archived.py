"""Migration 026 — add ``threads.archived`` column.

A thread the user archives is hidden from the thread list and listed only
under Archived, until its next row brings it back. Every existing thread
predates archiving, so the ``0`` default is correct for all of them.

Idempotent — the ADD COLUMN is guarded by a PRAGMA table_info presence check,
so fresh installs and re-runs are no-ops.

Usage: ``python backend/migrations/migration_026_threads_archived.py``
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


def needed(conn: sqlite3.Connection) -> bool:
    """Column still absent? Only databases predating archiving carry the gap."""
    return "archived" not in {row[1] for row in conn.execute("PRAGMA table_info(threads)")}


def apply(db_path: str) -> None:
    """Add ``threads.archived``. Idempotent — no-op when already present."""
    conn = connect(db_path)
    try:
        if needed(conn):
            conn.execute(
                "ALTER TABLE threads ADD COLUMN archived INTEGER NOT NULL DEFAULT 0"
            )
            conn.commit()
            print(f"[migration_026] added threads.archived (default 0) ({db_path})")
        else:
            print(f"[migration_026] threads.archived already present — no-op ({db_path})")
    finally:
        conn.close()


if __name__ == "__main__":
    apply(str(FileMapperService.get_db_path()))
