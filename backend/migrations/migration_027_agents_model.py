import os
import sqlite3
import sys

_BACKEND_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if _BACKEND_DIR not in sys.path:
    sys.path.insert(0, _BACKEND_DIR)

from migrations.connection import connect  # noqa: E402
from services.file_mapper_service import FileMapperService  # noqa: E402


def needed(conn: sqlite3.Connection) -> bool:
    return "model" not in {row[1] for row in conn.execute("PRAGMA table_info(agents)")}


def apply(db_path: str) -> None:
    conn = connect(db_path)
    try:
        if needed(conn):
            conn.execute("ALTER TABLE agents ADD COLUMN model TEXT")
            conn.commit()
            print(f"[migration_027] added agents.model ({db_path})")
        else:
            print(f"[migration_027] agents.model already present — no-op ({db_path})")
    finally:
        conn.close()


if __name__ == "__main__":
    apply(str(FileMapperService.get_db_path()))
