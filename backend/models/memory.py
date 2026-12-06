"""The ``memories`` keyword-index store: a dated ``line`` + ``body`` per memory,
walked by keyword and by ``[[id]]`` links.

:class:`MemoryRow` is the sole home of the SQL for its three tables
(``memories``, ``memory_keywords``, ``memory_links``); every write spans all
three inside one ``Database.transaction()``. ``memory_links.to_id`` carries no
ON DELETE cascade on purpose — a memory something still points at cannot go.
Keywords arrive already normalised: they are compared exactly, never rewritten.
"""

from __future__ import annotations

import json
from collections.abc import Sequence
from typing import ClassVar, NamedTuple

from models.model import Model
from services.database import Database


class MemoryPointer(NamedTuple):
    """One end of a link: id, date, line."""

    id: int
    happened_on: str
    line: str


class MemoryRecord(NamedTuple):
    """One memory in full: its row, its sorted keywords, and the pointers of its
    links out and the links pointing in."""

    id: int
    happened_on: str
    line: str
    body: str
    keywords: list[str]
    links_out: list[MemoryPointer]
    linked_from: list[MemoryPointer]


class MemoryHit(NamedTuple):
    """One :meth:`MemoryRow.search` hit: id, date, line, full keyword set."""

    id: int
    happened_on: str
    line: str
    keywords: list[str]


class MemoryRow(Model):
    """One ``memories`` row together with its keyword rows and its outgoing
    ``memory_links`` rows."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "happened_on", "line", "body", "created_at", "updated_at",
    )

    @classmethod
    def get_table(cls) -> str:
        return "memories"

    # Real columns (annotation-only; populated by Model.__init__ from kwargs /
    # hydrate, so mypy knows their types on attribute access).
    happened_on: str
    line: str
    body: str
    created_at: str
    updated_at: str

    # ── Write ───────────────────────────────────────────────────────────────

    @classmethod
    def write(
        cls,
        line: str,
        body: str,
        keywords: Sequence[str],
        happened_on: str | None,
        link_ids: Sequence[int],
        memory_id: int | None = None,
    ) -> tuple[int, str]:
        """Write a memory with its keyword and link children, updating
        ``memory_id`` in place when given. Returns ``(id, happened_on)`` — the
        date the row actually carries, which callers echo rather than guess.

        ``happened_on`` is required on insert; on update ``None`` leaves the
        stored date alone. An unknown ``memory_id`` raises :class:`ValueError`
        rather than writing orphan children — callers pre-check with
        :meth:`missing_ids` to answer nicely."""
        with Database.transaction() as conn:
            if memory_id is None:
                if happened_on is None:
                    raise ValueError(
                        "MemoryRow.write: a new memory needs a happened_on date"
                    )
                cursor = conn.execute(
                    "INSERT INTO memories (happened_on, line, body) VALUES (?, ?, ?)",
                    (happened_on, line, body),
                )
                row_id = int(cursor.lastrowid or 0)
                stored_on = happened_on
            else:
                existing = conn.execute(
                    "SELECT happened_on FROM memories WHERE id = ?", (memory_id,)
                ).fetchone()
                if existing is None:
                    raise ValueError(
                        f"MemoryRow.write: no memory with id {memory_id} to update"
                    )
                row_id = memory_id
                stored_on = happened_on if happened_on is not None else str(existing[0])
                conn.execute(
                    "UPDATE memories SET happened_on = ?, line = ?, body = ?, "
                    "updated_at = datetime('now') WHERE id = ?",
                    (stored_on, line, body, row_id),
                )

            conn.execute(
                "DELETE FROM memory_keywords WHERE memory_id = ?", (row_id,)
            )
            for keyword in dict.fromkeys(keywords):
                conn.execute(
                    "INSERT INTO memory_keywords (memory_id, keyword) VALUES (?, ?)",
                    (row_id, keyword),
                )

            conn.execute("DELETE FROM memory_links WHERE from_id = ?", (row_id,))
            for target in dict.fromkeys(link_ids):
                conn.execute(
                    "INSERT INTO memory_links (from_id, to_id) VALUES (?, ?)",
                    (row_id, target),
                )
            return row_id, stored_on

    # ── Reads ───────────────────────────────────────────────────────────────

    @classmethod
    def missing_ids(cls, ids: Sequence[int]) -> list[int]:
        """Which of ``ids`` name no memory, order preserved and duplicates
        dropped. The whole set rides one JSON-array parameter through
        ``json_each``, so a large id list never hits SQLite's bound-variable
        limit; empty input is a clean no-op."""
        unique = list(dict.fromkeys(ids))
        if not unique:
            return []
        rows = cls._bound_connection().execute(
            "SELECT id FROM memories WHERE id IN (SELECT value FROM json_each(?))",
            (json.dumps(unique),),
        ).fetchall()
        present = {int(row[0]) for row in rows}
        return [candidate for candidate in unique if candidate not in present]

    @classmethod
    def read(cls, memory_id: int) -> MemoryRecord | None:
        """One memory in full, or ``None`` when no row has that id. Keywords are
        sorted and both link directions are most-recent-first, so a walker keeps
        moving without a second read per hop."""
        conn = cls._bound_connection()
        row = conn.execute(
            "SELECT id, happened_on, line, body FROM memories WHERE id = ?",
            (memory_id,),
        ).fetchone()
        if row is None:
            return None

        keywords = [
            str(child[0])
            for child in conn.execute(
                "SELECT keyword FROM memory_keywords WHERE memory_id = ? "
                "ORDER BY keyword",
                (memory_id,),
            ).fetchall()
        ]
        links_out = [
            MemoryPointer(int(child[0]), str(child[1]), str(child[2]))
            for child in conn.execute(
                "SELECT m.id, m.happened_on, m.line FROM memory_links l "
                "JOIN memories m ON m.id = l.to_id WHERE l.from_id = ? "
                "ORDER BY m.happened_on DESC, m.id DESC",
                (memory_id,),
            ).fetchall()
        ]
        linked_from = [
            MemoryPointer(int(child[0]), str(child[1]), str(child[2]))
            for child in conn.execute(
                "SELECT m.id, m.happened_on, m.line FROM memory_links l "
                "JOIN memories m ON m.id = l.from_id WHERE l.to_id = ? "
                "ORDER BY m.happened_on DESC, m.id DESC",
                (memory_id,),
            ).fetchall()
        ]
        return MemoryRecord(
            int(row[0]), str(row[1]), str(row[2]), str(row[3]),
            keywords, links_out, linked_from,
        )

    @classmethod
    def search(cls, keywords: Sequence[str], limit: int = 24) -> list[MemoryHit]:
        """Every memory carrying ANY of ``keywords`` — exact match, no
        normalisation — ranked by how many it carries, then ``happened_on``
        desc, then id desc, capped at ``limit``. Each hit carries its own full
        keyword set.

        Raw SQL: the match-count ranking is beyond the AND-only structured
        filter builder. Empty ``keywords`` or ``limit <= 0`` is a clean no-op."""
        if not keywords or limit <= 0:
            return []
        conn = cls._bound_connection()
        hits: list[tuple[int, str, str]] = [
            (int(row[0]), str(row[1]), str(row[2]))
            for row in conn.execute(
                "SELECT m.id, m.happened_on, m.line FROM "
                "(SELECT memory_id, COUNT(*) AS matched FROM memory_keywords "
                " WHERE keyword IN (SELECT value FROM json_each(?)) "
                " GROUP BY memory_id) hits "
                "JOIN memories m ON m.id = hits.memory_id "
                "ORDER BY hits.matched DESC, m.happened_on DESC, m.id DESC "
                "LIMIT ?",
                (json.dumps(list(dict.fromkeys(keywords))), limit),
            ).fetchall()
        ]
        if not hits:
            return []

        keywords_by_id: dict[int, list[str]] = {}
        for row in conn.execute(
            "SELECT memory_id, keyword FROM memory_keywords "
            "WHERE memory_id IN (SELECT value FROM json_each(?)) ORDER BY keyword",
            (json.dumps([hit[0] for hit in hits]),),
        ).fetchall():
            keywords_by_id.setdefault(int(row[0]), []).append(str(row[1]))

        return [
            MemoryHit(hit[0], hit[1], hit[2], keywords_by_id.get(hit[0], []))
            for hit in hits
        ]
