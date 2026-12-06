//! identity and vault — 7 statements, copied verbatim from `backend/schema.sql`.
//!
//! Identity and the vault.
//!
//! Decision 19 keeps Chalie single-user. The v2 identity table is `users`, written
//! by hand below. `master_account` (`schema.sql:182`) is NOT ported — decision 31,
//! 6 Dec: "Drop it from migration. The first time a user runs the rust port they
//! must re-setup their account." It was v1's identity table, read at
//! `services/auth_service.py:53` and surfaced to the SPA as `has_master_account`
//! (`api/dto/auth.py:20`); in v2 that field becomes a `users` count, and a first v2
//! run means re-onboarding, not credential carry-over (pairs with decision 32,
//! fresh install only). Editing the unshipped initial migration rather than writing
//! a forward `DROP` is the same treatment decision 30 gave the bookkeeping trio.
//!
//! There is no rotation surface anywhere here — no password-reset token, no
//! email-verification column, no per-principal column on any other table.
//!
//! `vault_config` is a singleton row pinned by `CHECK (id = 1)`, and the vault's
//! key material is envelope encryption with a passphrase-derived KEK, NOT
//! Laravel's app-key `Encrypted<T>` (§6.4), so the BLOB columns stay BLOBs.

use laravel::db::AnyTransaction;

/// Every statement below is SQLite as `schema.sql` writes it. The schema builder is
/// not used anywhere in this file: partial indexes, `CHECK` state machines,
/// `COLLATE NOCASE` unique names, composite primary keys and `datetime('now')`
/// defaults are all inexpressible in it, and §6.3 settles that fidelity to
/// `schema.sql` beats builder purity.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        // Not from schema.sql: decision 19 names `users` as the identity table and
        // §6.2 derives it from `master_account`. It is deliberately the FIRST object
        // in this file so the identity table is the first thing a new database has.
        //
        // One row, and no rotation surface: `remember_token` is the only column
        // Laravel's auth needs that `master_account` never had, and there is no
        // password-reset token, no `email_verified_at`, no per-principal column
        // anywhere else in the schema. Decision 19 closed that, and this table is
        // where the closure is recorded.
        r#"
CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    remember_token TEXT,
    created_at TEXT DEFAULT (datetime('now'))
);
"#,
        // schema.sql:90 — table
        r#"
CREATE TABLE IF NOT EXISTS vault_config (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    kdf_salt        BLOB    NOT NULL,
    kdf_algorithm   TEXT    NOT NULL DEFAULT 'pbkdf2_sha256',
    kdf_iterations  INTEGER NOT NULL DEFAULT 600000,
    wrapped_dek     BLOB    NOT NULL,
    dek_nonce       BLOB    NOT NULL,
    created_at      TEXT,
    updated_at      TEXT
);
"#,
        // schema.sql:101 — table
        r#"
CREATE TABLE IF NOT EXISTS vault_secrets (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    scope                 TEXT    NOT NULL,
    scope_ref             TEXT    NOT NULL,
    encrypted_value       BLOB    NOT NULL,
    nonce                 BLOB    NOT NULL,
    migrated_from_fernet  INTEGER DEFAULT 0,
    created_at            TEXT
);
"#,
        // schema.sql:111 — index on vault_secrets
        r#"
CREATE INDEX IF NOT EXISTS idx_vault_secrets_scope     ON vault_secrets(scope);
"#,
        // schema.sql:112 — index on vault_secrets
        r#"
CREATE INDEX IF NOT EXISTS idx_vault_secrets_scope_ref ON vault_secrets(scope, scope_ref);
"#,
        // schema.sql:317 — table
        r#"
CREATE TABLE IF NOT EXISTS wrapper_tokens (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    wrapper_id TEXT NOT NULL UNIQUE,
    metadata TEXT NOT NULL DEFAULT '{}',
    last_seen_at TEXT,
    created_at TEXT NOT NULL,
    revoked_at TEXT
);
"#,
        // schema.sql:328 — index on wrapper_tokens
        r#"
CREATE INDEX IF NOT EXISTS idx_wrapper_tokens_hash
    ON wrapper_tokens(token_hash)
    WHERE revoked_at IS NULL;
"#,
        // schema.sql:387 — table
        r#"
CREATE TABLE IF NOT EXISTS projects (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    -- NOCASE so the person cannot hold "Work" and "work" as two labels: the
    -- UNIQUE index below rides this collation, so the collision is the
    -- database's call, not the endpoint's.
    name   TEXT NOT NULL UNIQUE COLLATE NOCASE,
    colour TEXT NOT NULL
);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
