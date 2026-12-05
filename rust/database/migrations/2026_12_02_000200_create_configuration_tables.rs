//! configuration and policy — 12 statements, copied verbatim from `backend/schema.sql`.
//!
//! Configuration, providers, and the policy table.
//!
//! Decision 17 moves `deployment_domain` and `ssl_enabled` out of `settings` and
//! into configuration — the two keys are named in the comment on the statement
//! below, and they stay in the table until the config layer that replaces them
//! ships. The table itself survives because the rest of `settings` is
//! user-editable state, not deploy-time configuration.
//!
//! `policy.setting` carries a `CHECK` state machine (allow/ask/deny) and the
//! table has no timestamp columns, which is why the seed that fills it is
//! versioned (see `database/seeders/policy.rs` and §12.22).

use laravel::db::AnyTransaction;

/// Every statement below is SQLite as `schema.sql` writes it. The schema builder is
/// not used anywhere in this file: partial indexes, `CHECK` state machines,
/// `COLLATE NOCASE` unique names, composite primary keys and `datetime('now')`
/// defaults are all inexpressible in it, and §6.3 settles that fidelity to
/// `schema.sql` beats builder purity.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        // schema.sql:117 — table
        r#"
CREATE TABLE IF NOT EXISTS tool_configs (
    id TEXT PRIMARY KEY,
    tool_name TEXT NOT NULL,
    config_key TEXT NOT NULL,
    config_value TEXT NOT NULL,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now')),
    UNIQUE(tool_name, config_key)
);
"#,
        // schema.sql:127 — index on tool_configs
        r#"
CREATE INDEX IF NOT EXISTS idx_tool_configs_tool ON tool_configs(tool_name);
"#,
        // schema.sql:132 — table
        r#"
CREATE TABLE IF NOT EXISTS providers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,
    platform TEXT NOT NULL,
    model TEXT NOT NULL,                     -- single model for this provider
    host TEXT,
    api_key BLOB,                            -- encrypted storage
    dimensions INTEGER,
    timeout INTEGER DEFAULT 120,
    supports_vision INTEGER DEFAULT 0,       -- BOOLEAN
    context_window INTEGER,                  -- NULL = ask the client (Gemini/Ollama query their API; OpenAI falls back to 128_000)
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now'))
);
"#,
        // schema.sql:147 — index on providers
        r#"
CREATE INDEX IF NOT EXISTS idx_providers_name ON providers(name);
"#,
        // schema.sql:148 — index on providers
        r#"
CREATE INDEX IF NOT EXISTS idx_providers_platform ON providers(platform);
"#,
        // schema.sql:153 — table
        //
        // Decision 17: TWO keys leave this table for configuration —
        //   `deployment_domain` (schema.sql:172) and `ssl_enabled` (schema.sql:175).
        // They stay in the table, and stay updatable from the brain dashboard, until
        // the v2 config layer exists; `database/seeders/settings.rs` still seeds them
        // and says so. Nothing else in `settings` migrates out: `api_key` and
        // `selected_provider_id` are live state, not deploy-time configuration.
        r#"
CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT UNIQUE NOT NULL,
    value TEXT,
    value_type TEXT DEFAULT 'string',
    description TEXT,
    is_sensitive INTEGER NOT NULL DEFAULT 0, -- BOOLEAN
    encrypted_value BLOB,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now'))
);
"#,
        // schema.sql:165 — index on settings
        r#"
CREATE INDEX IF NOT EXISTS idx_settings_key ON settings(key);
"#,
        // schema.sql:369 — table
        r#"
CREATE TABLE IF NOT EXISTS mcp_client_servers (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    host          TEXT NOT NULL,
    headers       TEXT NOT NULL DEFAULT '{}',
    enabled       INTEGER NOT NULL DEFAULT 1,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);
"#,
        // schema.sql:379 — index on mcp_client_servers
        r#"
CREATE INDEX IF NOT EXISTS idx_mcp_client_servers_enabled
    ON mcp_client_servers(enabled);
"#,
        // schema.sql:793 — table
        r#"
CREATE TABLE IF NOT EXISTS policy (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    channel    TEXT NOT NULL,
    permission TEXT NOT NULL,
    setting    TEXT NOT NULL CHECK (setting IN ('internal', 'allow', 'ask', 'deny')),
    UNIQUE (channel, permission)
);
"#,
        // schema.sql:801 — table
        r#"
CREATE TABLE IF NOT EXISTS policy_blocked_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    action_id TEXT NOT NULL,
    context TEXT NOT NULL,
    reason TEXT NOT NULL,
    params_json TEXT,
    created_at TEXT NOT NULL
);
"#,
        // schema.sql:810 — index on policy_blocked_log
        r#"
CREATE INDEX IF NOT EXISTS idx_policy_blocked_log_created ON policy_blocked_log(created_at DESC);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
