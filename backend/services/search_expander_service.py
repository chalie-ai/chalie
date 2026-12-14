


import json
import logging
import sqlite3
import threading
from typing import Optional, cast

from contracts.search_config import (
    SearchConfig,
    config_for_table,
    is_searchable,
    searchable_tables,
)
from services.database import Database

logger = logging.getLogger(__name__)

_QUEUE_KEY = "ses:queue"

_service_instance: Optional["SearchExpanderService"] = None
_instance_lock = threading.Lock()


def _get_service() -> "SearchExpanderService":
    global _service_instance
    if _service_instance is not None:
        return _service_instance
    with _instance_lock:
        if _service_instance is None:
            _service_instance = SearchExpanderService()
    return _service_instance


def enqueue(table: str, rowid: int) -> None:
    if config_for_table(table) is None:
        logger.warning("[SES] enqueue: unknown table '%s', ignoring", table)
        return
    _get_service().enqueue(table, rowid)


class SearchExpanderService:

    def __init__(self) -> None:
        self._event = threading.Event()

        from services.memory_store import get_shared_store
        self._store = get_shared_store()

    def enqueue(self, table: str, rowid: int) -> None:
        item = json.dumps({"table": table, "rowid": rowid})
        self._store.rpush(_QUEUE_KEY, item)
        self._event.set()

    def run(self) -> None:
        logger.info("[SES] Worker starting")
        self._self_heal()
        logger.info("[SES] Self-heal complete — entering event wait loop")

        while True:
            self._event.wait()
            self._event.clear()
            while True:
                item = self._dequeue()
                if item is None:
                    break
                self._process(item)

    def _dequeue(self) -> Optional[dict[str, object]]:
        raw = self._store.lpop(_QUEUE_KEY)
        if raw is None:
            return None
        try:
            return cast(dict[str, object], json.loads(raw))
        except (json.JSONDecodeError, TypeError) as e:
            logger.warning("[SES] Malformed queue item — skipping: %s (raw=%r)", e, raw)
            return None

    def _self_heal(self) -> None:
        try:
            conn = Database.conn()
            total = 0
            for table in searchable_tables():
                config = config_for_table(table)
                if config is None:
                    continue
                select = "rowid" + (f", {config.kind_column}" if config.kind_column else "")
                heal_pred = f"{config.indexed_column} IS NULL"
                rows = conn.execute(
                    f"SELECT {select} FROM {config.base_table} "
                    f"WHERE ({heal_pred}) AND {config.heal_where}"
                ).fetchall()
                enqueued = 0
                for r in rows:
                    if config.kind_column and not is_searchable(r[1]):
                        continue
                    self._store.rpush(_QUEUE_KEY, json.dumps({"table": table, "rowid": r[0]}))
                    enqueued += 1
                if enqueued:
                    logger.info("[SES] Self-heal enqueued %d row(s) (%s)", enqueued, table)
                total += enqueued
            if total:
                self._event.set()
        except Exception as e:
            logger.warning("[SES] Self-heal scan failed: %s", e)

    def _process(self, item: dict[str, object]) -> None:
        table = item.get("table")
        rowid = item.get("rowid")

        config = config_for_table(table) if isinstance(table, str) else None
        if config is None or not isinstance(table, str) or rowid is None:
            logger.warning("[SES] Invalid item — skipping: %r", item)
            return

        try:
            self._process_row(table, cast(int, rowid), config)
        except Exception as e:
            logger.warning("[SES] Processing failed for %s rowid=%s: %s", table, rowid, e)

    def _process_row(self, table: str, rowid: int, config: SearchConfig) -> None:
        conn = Database.conn()

        needed = list(dict.fromkeys(
            list(config.text_columns)
            + ([config.kind_column] if config.kind_column else [])
        ))
        row = conn.execute(
            f"SELECT {', '.join(needed)} FROM {config.base_table} WHERE rowid = ?",
            (rowid,)
        ).fetchone()
        if row is None:
            logger.debug("[SES] %s rowid=%s gone — skipping", table, rowid)
            return
        vals = dict(zip(needed, row))

        if config.kind_column and not is_searchable(vals[config.kind_column]):
            logger.warning(
                "[SES] no search config for kind=%s rowid=%s — skipping",
                vals[config.kind_column], rowid,
            )
            return

        with Database.transaction() as conn:
            self._mark_indexed(conn, rowid, config)

    def _mark_indexed(
        self, conn: sqlite3.Connection, rowid: int, config: SearchConfig,
    ) -> None:
        cols = list(config.fts_columns) + [config.indexed_column]
        row = conn.execute(
            f"SELECT {', '.join(cols)} FROM {config.base_table} WHERE rowid = ?",
            (rowid,)
        ).fetchone()
        if row is None:
            return
        fts_vals = dict(zip(config.fts_columns, row[:-1]))
        prior_indexed = row[-1]

        conn.execute(
            f"UPDATE {config.base_table} SET {config.indexed_column} = datetime('now') WHERE rowid = ?",
            (rowid,)
        )
        if not config.fts_table:
            return

        if prior_indexed is not None:
            self._delete_fts(conn, rowid, fts_vals, config)
        fts_cols = ", ".join(config.fts_columns)
        placeholders = ", ".join(["?"] * (len(config.fts_columns) + 1))
        fts_values = [fts_vals.get(col) or '' for col in config.fts_columns]
        try:
            conn.execute(
                f"INSERT INTO {config.fts_table}(rowid, {fts_cols}) VALUES ({placeholders})",
                (rowid, *fts_values)
            )
        except Exception as e:
            logger.warning("[SES] %s FTS sync failed for rowid=%s: %s", config.fts_table, rowid, e)

    def _delete_fts(
        self, conn: sqlite3.Connection, rowid: int,
        indexed: dict[str, object], config: SearchConfig,
    ) -> None:
        cols = ", ".join(config.fts_columns)
        placeholders = ", ".join(["?"] * (len(config.fts_columns) + 1))
        values = [indexed.get(col) or '' for col in config.fts_columns]
        try:
            conn.execute(
                f"INSERT INTO {config.fts_table}"
                f"({config.fts_table}, rowid, {cols}) "
                f"VALUES('delete', {placeholders})",
                (rowid, *values)
            )
        except Exception:
            try:
                conn.execute(f"DELETE FROM {config.fts_table} WHERE rowid = ?", (rowid,))
            except Exception as e:
                logger.warning("[SES] %s FTS delete failed for rowid=%s: %s", config.fts_table, rowid, e)


def search_expander_worker() -> None:
    service = SearchExpanderService()
    global _service_instance
    with _instance_lock:
        _service_instance = service
    service.run()
