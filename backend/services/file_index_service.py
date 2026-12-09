from __future__ import annotations

import logging
import os
import re

from services.database import Database
from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)


_FILE_INDEX_FTS_SCHEMA = """
CREATE VIRTUAL TABLE IF NOT EXISTS file_index_fts USING fts5(
    path,
    filename,
    content,
    mtime UNINDEXED,
    size UNINDEXED,
    tokenize='porter unicode61'
);
"""


class FileIndexService:
    """Push-only full-text index over Chalie's documents store."""

    def __init__(self, db_path: str | None = None):
        self.db_path = db_path or str(FileMapperService.get_file_index_db_path())
        self._ensure_schema()

    def _ensure_schema(self) -> None:
        conn = Database.conn(self.db_path)
        conn.executescript(_FILE_INDEX_FTS_SCHEMA)

    def upsert_content(self, path: str, content: str) -> None:
        filename = os.path.basename(path)
        try:
            stat = os.stat(path)
            mtime = stat.st_mtime
            size = stat.st_size
        except OSError as exc:
            logger.warning("[FileIndexService] Failed to stat %s: %s", path, exc)
            return

        try:
            with Database.transaction(self.db_path) as conn:
                conn.execute(
                    "DELETE FROM file_index_fts WHERE path = ?",
                    (path,),
                )
                conn.execute(
                    "INSERT INTO file_index_fts(path, filename, content, mtime, size) "
                    "VALUES (?, ?, ?, ?, ?)",
                    (path, filename, content, mtime, size),
                )
            logger.debug("[FileIndexService] Upserted %s", path)
        except Exception as exc:
            logger.error("[FileIndexService] Failed to upsert %s: %s", path, exc)

    def search(self, query: str, limit: int = 10) -> list[str]:
        words = re.findall(r"\w+", query)
        if not words:
            return []
        match = " ".join(f'"{word}"' for word in words)
        try:
            root = str(FileMapperService.get_documents_path()) + os.sep
            rows = Database.conn(self.db_path).execute(
                "SELECT path FROM file_index_fts WHERE file_index_fts MATCH ? "
                "AND substr(path, 1, ?) = ? ORDER BY rank LIMIT ?",
                (match, len(root), root, limit),
            ).fetchall()
            return [row["path"] for row in rows if os.path.isfile(row["path"])]
        except Exception as exc:
            logger.error("[FileIndexService] Search failed: %s", exc)
            return []
