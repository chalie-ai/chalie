import os
import sqlite3
import sys

_BACKEND_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if _BACKEND_DIR not in sys.path:
    sys.path.insert(0, _BACKEND_DIR)

from migrations.connection import connect  # noqa: E402
from services.file_mapper_service import FileMapperService  # noqa: E402


def needed(conn: sqlite3.Connection) -> bool:
    """Invoked by migrations.runner"""
    return conn.execute(
        "SELECT 1 FROM data_graph WHERE kind = 'document' LIMIT 1"
    ).fetchone() is not None


def apply(db_path: str) -> None:
    """Invoked by migrations.runner"""
    conn = connect(db_path)
    try:
        cursor = conn.execute(
            "DELETE FROM data_graph_edges "
            "WHERE from_id IN (SELECT id FROM data_graph WHERE kind = 'document') "
            "OR to_id IN (SELECT id FROM data_graph WHERE kind = 'document')"
        )
        edges_purged = cursor.rowcount

        from models.data_graph import DataGraphRow

        rows = conn.execute(
            "SELECT rowid, key, value, kind "
            "FROM data_graph WHERE kind = 'document'"
        ).fetchall()

        for rowid, key, value, kind in rows:
            DataGraphRow._purge_search_index(
                conn, rowid,
                {"key": key, "value": value, "kind": kind},
            )
            conn.execute("DELETE FROM data_graph WHERE rowid = ?", (rowid,))

        conn.commit()
        print(
            f"[migration_015] Purged {len(rows)} document kind data_graph row(s), "
            f"{edges_purged} edge(s) ({db_path})"
        )
    finally:
        conn.close()


if __name__ == "__main__":
    apply(str(FileMapperService.get_db_path()))
