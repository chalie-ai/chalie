import os
import sqlite3
import sys

_BACKEND_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if _BACKEND_DIR not in sys.path:
    sys.path.insert(0, _BACKEND_DIR)

from migrations.connection import connect  # noqa: E402
from services.file_mapper_service import FileMapperService  # noqa: E402

_UPDATE_SQL = (
    "UPDATE data_graph SET indexed_at = datetime('now') "
    "WHERE indexed_at IS NULL AND deleted_at IS NULL"
)


def needed(conn: sqlite3.Connection) -> bool:
    """Invoked by migrations.runner"""
    return conn.execute(
        "SELECT 1 FROM data_graph "
        "WHERE indexed_at IS NULL AND deleted_at IS NULL LIMIT 1"
    ).fetchone() is not None


def apply(db_path: str) -> None:
    """Invoked by migrations.runner"""
    conn = connect(db_path)
    try:
        cursor = conn.execute(_UPDATE_SQL)
        print(f"[migration_019] Updated {cursor.rowcount} row(s) in data_graph ({db_path})")
        conn.commit()
    finally:
        conn.close()


if __name__ == "__main__":
    apply(str(FileMapperService.get_db_path()))
