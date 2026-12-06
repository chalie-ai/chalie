//! legacy auth sessions — 2 statements, copied verbatim from `backend/schema.sql`.
//!
//! REMOVED HERE ON 6 DEC 2026, by Dylan: `schema_version` (`schema.sql:277`),
//! `database_lineage` (`:299`) and `schema_migrations` (`:822`). Decision 18
//! option D — in-place forward-only migrations against one live file — orphaned
//! all three: Laravel's own `migrations` table replaces `schema_migrations`, and
//! the other two belong to the per-release-file model option D deleted. Nothing
//! in v2 ever wrote to them, and no v2 database had shipped, so they were edited
//! out of the unshipped initial migration rather than dropped by a forward
//! migration (`laravel-rust-0.2.0/docs/migrations.md`: migrations are
//! forward-only, but an unshipped migration is edited and rebuilt).
//!
//! `auth_sessions` stays, and is NOT in the same category: it is live in v1
//! (`backend/services/auth_session_service.py`, exercised by
//! `backend/tests/test_preflight_login.py`). Whether the framework's `sessions`
//! table (`0001_01_01_000000`) replaces it is a question for the auth pass, not
//! one to settle silently in a schema migration.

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
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
