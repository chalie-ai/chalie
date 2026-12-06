"""FileIndexService — push-only full-text index over Chalie's documents store.

Owns a single FTS5 table in ``data/file_index.sqlite``.  Rows are written
only by the file parser when a document is saved into the documents store:
the document's extracted text, or the vision description of an image.
Nothing walks the disk — there is no watcher, no crawl, and no reconcile
step.

:py:meth:`FileIndexService.search` reads only the documents store and skips
files that no longer exist, so rows an older build wrote for files elsewhere
are never returned.
"""

from __future__ import annotations

import logging
import os
import re

from services.database import Database
from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)

# ── FTS5 schema ───────────────────────────────────────────────────────────────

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
    """Push-only full-text index over Chalie's documents store.

    Manages a single FTS5 table in ``data/file_index.sqlite``.  The sole
    writer is the file parser: when a document is saved into the documents
    store, :meth:`upsert_content` records its extracted text (or, for an
    image, the vision description).  Nothing walks the disk — no watcher,
    no crawl, no reconcile.

    Public API:
    - :meth:`upsert_content`: delete-then-insert a row for *path* with given content.
    - :meth:`search`: return matching file paths, restricted to files under
      the documents store that still exist on disk.
    """

    def __init__(self, db_path: str | None = None):
        """Initialize the file index service.

        Args:
            db_path: Path to the SQLite database.  Defaults to
                ``data/file_index.sqlite``.  Constructor-overridable for tests.
        """
        self.db_path = db_path or str(FileMapperService.get_file_index_db_path())
        self._ensure_schema()

    def _ensure_schema(self) -> None:
        """Create the FTS5 table if it doesn't exist."""
        conn = Database.conn(self.db_path)
        conn.executescript(_FILE_INDEX_FTS_SCHEMA)

    def upsert_content(self, path: str, content: str) -> None:
        """Upsert a row for *path* with the given *content*.

        Deletes any existing row for *path*, then inserts a new row with the
        file's content, filename, mtime, and size.  Per-file failures are
        logged and skipped.
        """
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
        """Search the index for documents containing every word of *query*.

        Returns a list of file paths, limited to *limit* results and ordered
        by FTS5's built-in relevance ranking.  The query is plain text, never
        FTS5 syntax: each word is quoted, so punctuation or operators in it
        cannot raise a syntax error.  Only rows under the documents store are
        considered; the store filter runs in SQL before the limit, and rows
        whose file no longer exists on disk are dropped afterwards.
        """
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
