
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        r#"
CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    remember_token TEXT,
    created_at TEXT DEFAULT (datetime('now'))
);
"#,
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
        r#"
CREATE INDEX IF NOT EXISTS idx_vault_secrets_scope     ON vault_secrets(scope);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_vault_secrets_scope_ref ON vault_secrets(scope, scope_ref);
"#,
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
        r#"
CREATE INDEX IF NOT EXISTS idx_wrapper_tokens_hash
    ON wrapper_tokens(token_hash)
    WHERE revoked_at IS NULL;
"#,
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
