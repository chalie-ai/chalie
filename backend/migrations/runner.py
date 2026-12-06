from __future__ import annotations

import importlib
import logging
import os
import sqlite3

from migrations.connection import connect

logger = logging.getLogger(__name__)

_STEPS: tuple[tuple[str, str], ...] = (
    ("compactions-table-migration-v1", "migrations.migration_002_compactions_table"),
    ("tool-calls-drop-invoked-by-v1", "migrations.migration_011_drop_tool_calls_invoked_by"),
    ("tool-calls-drop-ephemeral-v1", "migrations.migration_012_drop_tool_calls_ephemeral"),
    ("tool-calls-id-primary-key-v1", "migrations.migration_014_tool_calls_id_primary_key"),
    ("transcript-settled-backfill-v1", "migrations.migration_006_transcript_settled"),
    ("scheduled-items-cron-wipe-v1", "migrations.migration_007_scheduler_cron"),
    ("scheduled-items-prompt-only-v2", "migrations.migration_008_scheduler_prompt_only"),
    ("system-kind-split-migration-v1", "migrations.migration_009_system_kind_split"),
    ("search-indexed-at-backfill-v1", "migrations.migration_019_search_indexed_at_backfill"),
    ("data-graph-document-purge-v1", "migrations.migration_015_purge_document_data_graph_rows"),
    ("providers-context-window-v1", "migrations.migration_016_providers_context_window"),
    ("llm-call-log-timings-v1", "migrations.migration_017_llm_call_log_timings"),
    ("usage-type-foreground-background-v1", "migrations.migration_018_usage_type_foreground_background"),
    ("user-synthesis-seed-v1", "migrations.migration_020_seed_user_synthesis"),
    ("mcp-server-token-removal-v1", "migrations.migration_021_drop_mcp_server_token"),
    ("transcript-joined-column-v1", "migrations.migration_022_transcript_joined"),
    ("plan-tasks-table-v1", "migrations.migration_023_plan_tasks"),
    ("agents-table-v1", "migrations.migration_024_agents"),
    ("message-queue-table-v1", "migrations.migration_025_message_queue"),
    ("threads-archived-column-v1", "migrations.migration_026_threads_archived"),
)

_LEGACY_STEMS: dict[str, tuple[str, ...]] = {
    "scheduled-items-prompt-only-v2": ("scheduled-items-prompt-only-v1",),
}


def run_all(db_path: str) -> None:
    conn = connect(db_path)
    try:
        if not _ledger_exists(conn):
            logger.warning(
                "[migrations] schema_migrations table missing — provisioning "
                "has not run against %s; skipping all startup migrations", db_path,
            )
            return
        recorded = {row[0] for row in conn.execute("SELECT key FROM schema_migrations")}
        for key, module_path in _STEPS:
            if key not in recorded:
                _run_step(conn, db_path, key, module_path)
    finally:
        conn.close()


def _run_step(conn: sqlite3.Connection, db_path: str, key: str, module_path: str) -> None:
    try:
        if _legacy_sentinel_exists(db_path, key):
            _record(conn, db_path, key, "sentinel")
            logger.info("[migrations] %s: imported pre-ledger sentinel — already applied", key)
            return
        module = importlib.import_module(module_path)
        if not module.needed(conn):
            _record(conn, db_path, key, "noop")
            logger.info("[migrations] %s: not needed — database already in target shape", key)
            return
        module.apply(db_path)
        _record(conn, db_path, key, "applied")
        logger.info("[migrations] %s: applied", key)
    except Exception as exc:
        logger.warning(
            "[migrations] %s skipped (will retry next boot): %s", key, exc, exc_info=True
        )


def _record(conn: sqlite3.Connection, db_path: str, key: str, outcome: str) -> None:
    for stem in (key, *_LEGACY_STEMS.get(key, ())):
        open(os.path.join(os.path.dirname(db_path), f".{stem}.done"), "a").close()
    conn.execute(
        "INSERT INTO schema_migrations (key, outcome) VALUES (?, ?)", (key, outcome)
    )
    conn.commit()


def _legacy_sentinel_exists(db_path: str, key: str) -> bool:
    return os.path.exists(os.path.join(os.path.dirname(db_path), f".{key}.done"))


def _ledger_exists(conn: sqlite3.Connection) -> bool:
    return conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations'"
    ).fetchone() is not None
