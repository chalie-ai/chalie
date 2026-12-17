from __future__ import annotations

import json
import re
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


class MemoryMatch(NamedTuple):
    """One pointer for a message: id, date, line and the keywords the message said."""

    id: int
    happened_on: str
    line: str
    matched: list[str]


class MemoryChange(NamedTuple):
    """One memory touched in a window: id, date, line, body, sorted keywords."""

    id: int
    happened_on: str
    line: str
    body: str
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

    happened_on: str
    line: str
    body: str
    created_at: str
    updated_at: str

    @classmethod
    def count(cls, user_id: int, /) -> int:
        return cls.filter("user_id", user_id).count()

    @classmethod
    def write(
        cls,
        user_id: int,
        line: str,
        body: str,
        keywords: Sequence[str],
        happened_on: str | None,
        link_ids: Sequence[int],
        memory_id: int | None = None,
    ) -> tuple[int, str]:
        with Database.transaction() as conn:
            if memory_id is None:
                if happened_on is None:
                    raise ValueError(
                        "MemoryRow.write: a new memory needs a happened_on date"
                    )
                cursor = conn.execute(
                    "INSERT INTO memories (user_id, happened_on, line, body) "
                    "VALUES (?, ?, ?, ?)",
                    (user_id, happened_on, line, body),
                )
                row_id = int(cursor.lastrowid or 0)
                stored_on = happened_on
            else:
                existing = conn.execute(
                    "SELECT happened_on FROM memories WHERE id = ? AND user_id = ?",
                    (memory_id, user_id),
                ).fetchone()
                if existing is None:
                    raise ValueError(
                        f"MemoryRow.write: no memory with id {memory_id} to update"
                    )
                row_id = memory_id
                stored_on = happened_on if happened_on is not None else str(existing[0])
                conn.execute(
                    "UPDATE memories SET happened_on = ?, line = ?, body = ?, "
                    "updated_at = datetime('now') WHERE id = ? AND user_id = ?",
                    (stored_on, line, body, row_id, user_id),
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
                if conn.execute(
                    "SELECT 1 FROM memories WHERE id = ? AND user_id = ?",
                    (target, user_id),
                ).fetchone() is not None:
                    conn.execute(
                        "INSERT INTO memory_links (from_id, to_id) VALUES (?, ?)",
                        (row_id, target),
                    )
            return row_id, stored_on

    @classmethod
    def delete_with_replacement(
        cls, user_id: int, memory_id: int, replaced_by: int | None = None
    ) -> list[int]:
        with Database.transaction() as conn:
            if conn.execute(
                "SELECT 1 FROM memories WHERE id = ? AND user_id = ?",
                (memory_id, user_id),
            ).fetchone() is None:
                raise ValueError(
                    f"MemoryRow.delete_with_replacement: no memory with id {memory_id}"
                )
            if replaced_by is not None:
                if replaced_by == memory_id:
                    raise ValueError(
                        f"MemoryRow.delete_with_replacement: memory {memory_id} cannot "
                        "replace itself"
                    )
                if conn.execute(
                    "SELECT 1 FROM memories WHERE id = ? AND user_id = ?",
                    (replaced_by, user_id),
                ).fetchone() is None:
                    raise ValueError(
                        f"MemoryRow.delete_with_replacement: no memory with id "
                        f"{replaced_by} to supersede {memory_id}"
                    )

            linkers = [
                int(row[0])
                for row in conn.execute(
                    "SELECT l.from_id FROM memory_links l "
                    "JOIN memories m ON m.id = l.from_id AND m.user_id = ? "
                    "WHERE l.to_id = ? ORDER BY l.from_id",
                    (user_id, memory_id),
                ).fetchall()
            ]
            if linkers and replaced_by is None:
                named = ", ".join(str(linker) for linker in linkers)
                raise ValueError(
                    f"MemoryRow.delete_with_replacement: memories {named} link to "
                    f"{memory_id}; pass replaced_by to point them at its replacement"
                )

            rewritten: list[int] = []
            if replaced_by is not None:
                token = f"[[{memory_id}]]"
                for linker in linkers:
                    row = conn.execute(
                        "SELECT body FROM memories WHERE id = ?", (linker,)
                    ).fetchone()
                    body = "" if row is None else str(row[0])
                    if linker == replaced_by:
                        conn.execute(
                            "UPDATE memories SET body = ?, updated_at = datetime('now') "
                            "WHERE id = ?",
                            (body.replace(token, "").strip(), linker),
                        )
                    else:
                        conn.execute(
                            "UPDATE memories SET body = ?, updated_at = datetime('now') "
                            "WHERE id = ?",
                            (body.replace(token, f"[[{replaced_by}]]"), linker),
                        )
                    conn.execute(
                        "DELETE FROM memory_links WHERE from_id = ? AND to_id = ?",
                        (linker, memory_id),
                    )
                    if replaced_by != linker and conn.execute(
                        "SELECT 1 FROM memory_links WHERE from_id = ? AND to_id = ?",
                        (linker, replaced_by),
                    ).fetchone() is None:
                        conn.execute(
                            "INSERT INTO memory_links (from_id, to_id) VALUES (?, ?)",
                            (linker, replaced_by),
                        )
                    rewritten.append(linker)

            conn.execute(
                "DELETE FROM memory_keywords WHERE memory_id = ?", (memory_id,)
            )
            conn.execute("DELETE FROM memory_links WHERE from_id = ?", (memory_id,))
            conn.execute("DELETE FROM memories WHERE id = ?", (memory_id,))
            return rewritten

    @classmethod
    def missing_ids(cls, user_id: int, ids: Sequence[int]) -> list[int]:
        unique = list(dict.fromkeys(ids))
        if not unique:
            return []
        rows = cls._bound_connection().execute(
            "SELECT id FROM memories WHERE user_id = ? "
            "AND id IN (SELECT value FROM json_each(?))",
            (user_id, json.dumps(unique)),
        ).fetchall()
        present = {int(row[0]) for row in rows}
        return [candidate for candidate in unique if candidate not in present]

    @classmethod
    def read(cls, user_id: int, memory_id: int) -> MemoryRecord | None:
        conn = cls._bound_connection()
        row = conn.execute(
            "SELECT id, happened_on, line, body FROM memories "
            "WHERE id = ? AND user_id = ?",
            (memory_id, user_id),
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
                "JOIN memories m ON m.id = l.to_id AND m.user_id = ? "
                "WHERE l.from_id = ? "
                "ORDER BY m.happened_on DESC, m.id DESC",
                (user_id, memory_id),
            ).fetchall()
        ]
        linked_from = [
            MemoryPointer(int(child[0]), str(child[1]), str(child[2]))
            for child in conn.execute(
                "SELECT m.id, m.happened_on, m.line FROM memory_links l "
                "JOIN memories m ON m.id = l.from_id AND m.user_id = ? "
                "WHERE l.to_id = ? "
                "ORDER BY m.happened_on DESC, m.id DESC",
                (user_id, memory_id),
            ).fetchall()
        ]
        return MemoryRecord(
            int(row[0]), str(row[1]), str(row[2]), str(row[3]),
            keywords, links_out, linked_from,
        )

    @classmethod
    def search(
        cls, user_id: int, keywords: Sequence[str], limit: int = 24
    ) -> list[MemoryHit]:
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
                "JOIN memories m ON m.id = hits.memory_id AND m.user_id = ? "
                "ORDER BY hits.matched DESC, m.happened_on DESC, m.id DESC "
                "LIMIT ?",
                (json.dumps(list(dict.fromkeys(keywords))), user_id, limit),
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

    @classmethod
    def records_page(
        cls, user_id: int, offset: int, limit: int, q: str | None
    ) -> tuple[list[MemoryRecord], bool]:
        if limit <= 0:
            return [], False
        conn = cls._bound_connection()
        args: list[str | int] = [user_id]
        clause = "WHERE user_id = ? "
        if q:
            pattern = (
                "%" + q.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"
            )
            clause += (
                "AND (line LIKE ? ESCAPE '\\' OR body LIKE ? ESCAPE '\\' "
                "OR EXISTS (SELECT 1 FROM memory_keywords k "
                "WHERE k.memory_id = memories.id AND k.keyword LIKE ? ESCAPE '\\')) "
            )
            args += [pattern, pattern, pattern]
        args += [limit + 1, offset]
        rows = conn.execute(
            "SELECT id, happened_on, line, body FROM memories "
            + clause
            + "ORDER BY happened_on DESC, id DESC LIMIT ? OFFSET ?",
            args,
        ).fetchall()
        has_more = len(rows) > limit
        page = rows[:limit]
        if not page:
            return [], has_more

        ids = json.dumps([int(row[0]) for row in page])
        keywords_by_id: dict[int, list[str]] = {}
        for row in conn.execute(
            "SELECT memory_id, keyword FROM memory_keywords "
            "WHERE memory_id IN (SELECT value FROM json_each(?)) ORDER BY keyword",
            (ids,),
        ).fetchall():
            keywords_by_id.setdefault(int(row[0]), []).append(str(row[1]))

        links_out_by_id: dict[int, list[MemoryPointer]] = {}
        for row in conn.execute(
            "SELECT l.from_id, m.id, m.happened_on, m.line FROM memory_links l "
            "JOIN memories m ON m.id = l.to_id AND m.user_id = ? "
            "WHERE l.from_id IN (SELECT value FROM json_each(?)) "
            "ORDER BY m.happened_on DESC, m.id DESC",
            (user_id, ids),
        ).fetchall():
            links_out_by_id.setdefault(int(row[0]), []).append(
                MemoryPointer(int(row[1]), str(row[2]), str(row[3]))
            )

        linked_from_by_id: dict[int, list[MemoryPointer]] = {}
        for row in conn.execute(
            "SELECT l.to_id, m.id, m.happened_on, m.line FROM memory_links l "
            "JOIN memories m ON m.id = l.from_id AND m.user_id = ? "
            "WHERE l.to_id IN (SELECT value FROM json_each(?)) "
            "ORDER BY m.happened_on DESC, m.id DESC",
            (user_id, ids),
        ).fetchall():
            linked_from_by_id.setdefault(int(row[0]), []).append(
                MemoryPointer(int(row[1]), str(row[2]), str(row[3]))
            )

        return [
            MemoryRecord(
                int(row[0]), str(row[1]), str(row[2]), str(row[3]),
                keywords_by_id.get(int(row[0]), []),
                links_out_by_id.get(int(row[0]), []),
                linked_from_by_id.get(int(row[0]), []),
            )
            for row in page
        ], has_more

    @classmethod
    def changed_between(
        cls, user_id: int, start: str, end: str
    ) -> list[MemoryChange]:
        conn = cls._bound_connection()
        rows = conn.execute(
            "SELECT id, happened_on, line, body FROM memories "
            "WHERE user_id = ? AND ((created_at >= ? AND created_at <= ?) "
            "OR (updated_at >= ? AND updated_at <= ?)) ORDER BY id",
            (user_id, start, end, start, end),
        ).fetchall()
        if not rows:
            return []

        keywords_by_id: dict[int, list[str]] = {}
        for row in conn.execute(
            "SELECT memory_id, keyword FROM memory_keywords "
            "WHERE memory_id IN (SELECT value FROM json_each(?)) ORDER BY keyword",
            (json.dumps([int(item[0]) for item in rows]),),
        ).fetchall():
            keywords_by_id.setdefault(int(row[0]), []).append(str(row[1]))

        return [
            MemoryChange(
                int(row[0]), str(row[1]), str(row[2]), str(row[3]),
                keywords_by_id.get(int(row[0]), []),
            )
            for row in rows
        ]

    @classmethod
    def matches(
        cls, user_id: int, text: str, per_keyword: int = 3, total: int = 24
    ) -> list[MemoryMatch]:
        haystack = " ".join(text.split()).lower()
        if not haystack or per_keyword <= 0 or total <= 0:
            return []
        conn = cls._bound_connection()

        vocabulary = [
            str(row[0])
            for row in conn.execute(
                "SELECT DISTINCT k.keyword FROM memory_keywords k "
                "JOIN memories m ON m.id = k.memory_id WHERE m.user_id = ?",
                (user_id,),
            ).fetchall()
        ]
        matched = [
            keyword
            for keyword in vocabulary
            if keyword in haystack
            and re.search(r"(?<!\w)" + re.escape(keyword) + r"(?!\w)", haystack)
        ]
        if not matched:
            return []

        candidates: list[tuple[int, str, str]] = [
            (int(row[0]), str(row[1]), str(row[2]))
            for row in conn.execute(
                "SELECT m.id, m.happened_on, m.line FROM "
                "(SELECT memory_id, "
                " SUM(keyword IN (SELECT value FROM json_each(?))) AS matched,"
                " COUNT(*) AS total FROM memory_keywords "
                " WHERE memory_id IN (SELECT memory_id FROM memory_keywords"
                "  WHERE keyword IN (SELECT value FROM json_each(?)))"
                " GROUP BY memory_id) hits "
                "JOIN memories m ON m.id = hits.memory_id AND m.user_id = ? "
                "ORDER BY hits.matched DESC, "
                " CAST(hits.matched AS REAL) / hits.total DESC, "
                " m.happened_on DESC, m.id DESC",
                (json.dumps(matched), json.dumps(matched), user_id),
            ).fetchall()
        ]
        if not candidates:
            return []

        matched_by_id: dict[int, list[str]] = {}
        for row in conn.execute(
            "SELECT memory_id, keyword FROM memory_keywords "
            "WHERE memory_id IN (SELECT value FROM json_each(?)) "
            " AND keyword IN (SELECT value FROM json_each(?)) "
            "ORDER BY keyword",
            (
                json.dumps([candidate[0] for candidate in candidates]),
                json.dumps(matched),
            ),
        ).fetchall():
            matched_by_id.setdefault(int(row[0]), []).append(str(row[1]))

        places: dict[str, int] = {}
        pointers: list[MemoryMatch] = []
        for candidate in candidates:
            said = matched_by_id.get(candidate[0], [])
            if not any(places.get(keyword, 0) < per_keyword for keyword in said):
                continue
            for keyword in said:
                places[keyword] = places.get(keyword, 0) + 1
            pointers.append(MemoryMatch(candidate[0], candidate[1], candidate[2], said))
            if len(pointers) >= total:
                break
        return pointers
