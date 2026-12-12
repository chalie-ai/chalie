import sqlite3


def vec0_upsert(conn: sqlite3.Connection, table: str, rowid: int, blob: bytes) -> None:
    conn.execute(f"DELETE FROM {table} WHERE rowid = ?", (rowid,))
    conn.execute(
        f"INSERT INTO {table} (rowid, embedding) VALUES (?, ?)",
        (rowid, blob),
    )
