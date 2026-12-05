//! legacy bookkeeping — 5 statements, copied verbatim from `backend/schema.sql`.
//!
//! Python-era bookkeeping, carried for a faithful copy and nothing else.
//!
//! §6.2 lists these four as "dropped outright": Laravel's `migrations` table
//! replaces `schema_migrations`, `database_lineage` belongs to the per-release
//! file model that decision 18 option D killed, `schema_version` belongs to the
//! same service, and `auth_sessions` is replaced by the `sessions` table
//! (`0001_01_01_000000`).
//!
//! They are still created here, for one reason: pass 1A's acceptance criterion is
//! the 37 real tables of `backend/schema.sql`, and dropping them makes that
//! count 33. Deleting them from a live v2 database is a separate FORWARD
//! migration (§6.5: forward-only, no down), which is also the only safe shape
//! once real rows exist. This file is the thing to delete when that decision is
//! taken, and nothing in v2 may write to these tables.

use laravel::db::AnyTransaction;

/// Every statement below is SQLite as `schema.sql` writes it. The schema builder is
/// not used anywhere in this file: partial indexes, `CHECK` state machines,
/// `COLLATE NOCASE` unique names, composite primary keys and `datetime('now')`
/// defaults are all inexpressible in it, and §6.3 settles that fidelity to
/// `schema.sql` beats builder purity.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        // schema.sql:74 — table
        r#"
CREATE TABLE IF NOT EXISTS auth_sessions (
    token TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
"#,
        // schema.sql:80 — index on auth_sessions
        r#"
CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires ON auth_sessions(expires_at);
"#,
        // schema.sql:277 — table
        r#"
CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY,
    applied_at TEXT DEFAULT (datetime('now'))
);
"#,
        // schema.sql:299 — table
        r#"
CREATE TABLE IF NOT EXISTS database_lineage (
    version       TEXT PRIMARY KEY,
    source_file   TEXT,
    completed_at  TEXT NOT NULL,
    failed_tables TEXT NOT NULL DEFAULT ''
);
"#,
        // schema.sql:822 — table
        r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    key        TEXT PRIMARY KEY,
    outcome    TEXT NOT NULL CHECK (outcome IN ('applied', 'noop', 'sentinel')),
    applied_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
