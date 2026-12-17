from __future__ import annotations

import logging
import math
import re
import sqlite3
from typing import ClassVar, Self, cast

from contracts.search_config import DATA_GRAPH_SEARCH, SearchConfig, register_kind
from models.model import Model
from models.query import Query
from services._fts_delete import fts5_external_delete
from services.search_expander_service import enqueue
from services.time_utils import utc_now

logger = logging.getLogger(__name__)


class DataGraphRow(Model):
    """The shared ``data_graph`` shell: field storage + CRUD + the reinforce path,
    kind-bound reads, and the post-commit FTS/vec write-sync."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "kind", "key", "value", "storage_strength", "retrieval_weight",
        "salience_score", "evidence_count", "first_seen_at", "last_confirmed_at",
        "last_accessed_at", "source", "deleted_at", "active", "indexed_at",
        "valid_from", "valid_to",
    )

    @classmethod
    def get_table(cls) -> str:
        return "data_graph"

    user_id: int
    kind: str
    key: str
    value: str | None
    storage_strength: float
    retrieval_weight: float
    salience_score: float
    evidence_count: int
    first_seen_at: str
    last_confirmed_at: str
    last_accessed_at: str | None
    source: str | None
    deleted_at: str | None
    active: int
    indexed_at: str | None
    valid_from: str | None
    valid_to: str | None

    KIND: ClassVar[str]

    __search__: ClassVar[SearchConfig | None] = DATA_GRAPH_SEARCH

    _REINFORCE_BOOST: ClassVar[float] = 0.05

    def __init_subclass__(cls, **kwargs: object) -> None:
        super().__init_subclass__(**kwargs)
        kind = cls.__dict__.get("KIND")
        if kind is not None:
            register_kind(kind, cls.__search__)

    def save(self) -> Self:
        is_insert = self.id is None
        super().save()
        if is_insert and self.id is not None:
            self._sync_search_index()
        return self

    def _sync_search_index(self) -> None:
        if self.__search__ is None:
            return
        try:
            enqueue("data_graph", cast("int", self.id))
        except Exception:
            logger.warning(
                "[DATA GRAPH] search-index enqueue failed for id=%s", self.id, exc_info=True
            )

    @classmethod
    def _purge_search_index(
        cls, conn: sqlite3.Connection, rowid: int, indexed: dict[str, object]
    ) -> None:
        config = cls.__search__
        if config is None:
            return
        fts5_external_delete(
            conn, config.fts_table, rowid,
            {col: cast("str | None", indexed.get(col)) for col in config.fts_columns},
        )

    @classmethod
    def live(cls, user_id: int, kind: str | None = None) -> Query[Self]:
        resolved = kind if kind is not None else cls.KIND
        return (cls.filter("user_id", user_id)
                   .filter("kind", resolved)
                   .filter("active", 1)
                   .filter("deleted_at", None, "IS"))

    @classmethod
    def search(cls, user_id: int, query: str, k: int) -> list[Self]:
        kind = cls.KIND
        safe = re.sub(r"[^\w\s]", " ", query or "")
        terms = " OR ".join(f'"{w}"*' for w in safe.split() if w)
        if not terms:
            return []
        try:
            cursor = cls._bound_connection().execute(
                "SELECT d.* FROM data_graph_fts "
                "JOIN data_graph d ON d.rowid = data_graph_fts.rowid "
                "WHERE data_graph_fts MATCH ? AND d.kind = ? "
                "AND d.user_id = ? "
                "AND d.active = 1 AND d.deleted_at IS NULL "
                "ORDER BY data_graph_fts.rank LIMIT ?",
                (terms, kind, user_id, k),
            )
            return [cls.hydrate(row) for row in cursor.fetchall()]
        except Exception:
            logger.debug(
                "[DATA GRAPH] FTS search failed (non-fatal) for kind=%s", kind, exc_info=True
            )
            return []

    @classmethod
    def records_page(
        cls, user_id: int, kind: str, q: str, limit: int, offset: int
    ) -> list[dict[str, object]]:
        cursor = cls._bound_connection().execute(
            "SELECT first_seen_at AS created, last_accessed_at AS last_accessed, "
            "key, value "
            "FROM data_graph "
            "WHERE user_id = ? AND kind = ? AND active = 1 AND deleted_at IS NULL "
            "AND (? = '' OR key LIKE ? OR value LIKE ?) "
            "ORDER BY last_accessed_at IS NULL, last_accessed_at DESC, first_seen_at DESC "
            "LIMIT ? OFFSET ?",
            (user_id, kind, q, f"%{q}%", f"%{q}%", limit, offset),
        )
        return [dict(row) for row in cursor.fetchall()]

    def reinforce(self) -> Self:
        now = utc_now().isoformat()
        self.evidence_count += 1
        boost = self._REINFORCE_BOOST / math.log2(self.evidence_count + 1)
        self.storage_strength = min(1.0, self.storage_strength + boost)
        self.retrieval_weight = 1.0
        self.last_confirmed_at = now
        self.last_accessed_at = now
        return self.save()
