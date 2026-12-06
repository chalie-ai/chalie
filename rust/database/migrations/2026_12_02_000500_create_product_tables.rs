
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        r#"
CREATE TABLE IF NOT EXISTS scheduled_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,          -- also the thread's turn_id on the 'schedule' channel (§13.1). AUTOINCREMENT: a cancelled schedule's id is never reissued, so a dead thread can never be re-entered.
    message TEXT NOT NULL,
    start_at TEXT NOT NULL,                         -- UTC activation floor; the cron never fires before this instant
    cron_minute TEXT NOT NULL DEFAULT '*',          -- crontab minute expr, 0-59 USER-LOCAL; '*' = every (also N, N-M, */S, N-M/S, comma-union)
    cron_hour   TEXT NOT NULL DEFAULT '*',          -- crontab hour expr, 0-23 USER-LOCAL; '*' = every
    cron_dom    TEXT NOT NULL DEFAULT '*',          -- crontab day-of-month expr, 1-31 USER-LOCAL; '*' = every
    cron_month  TEXT NOT NULL DEFAULT '*',          -- crontab month expr, 1-12 USER-LOCAL; '*' = every
    cron_dow    TEXT NOT NULL DEFAULT '*',          -- crontab day-of-week expr, 0-7 USER-LOCAL (0 or 7 = Sun); '*' = every. Vixie: dom & dow OR only when BOTH restricted
    enabled INTEGER NOT NULL DEFAULT 1,             -- 0 = disabled: the poller skips it (series paused)
    channel TEXT,                                   -- creating context's channel (audit only; the fire always runs on 'schedule')
    created_by_session TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_scheduled_items_enabled ON scheduled_items(enabled, start_at);
"#,
        r#"
CREATE TABLE IF NOT EXISTS lists (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    list_type TEXT NOT NULL DEFAULT 'checklist',
    metadata TEXT NOT NULL DEFAULT '{}',      -- JSONB
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    deleted_at TEXT
);
"#,
        r#"
CREATE UNIQUE INDEX IF NOT EXISTS idx_lists_name_unique
    ON lists(name COLLATE NOCASE)
    WHERE deleted_at IS NULL;
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_lists_active ON lists(created_at DESC) WHERE deleted_at IS NULL;
"#,
        r#"
CREATE TABLE IF NOT EXISTS list_items (
    id TEXT PRIMARY KEY,
    list_id TEXT NOT NULL REFERENCES lists(id),
    content TEXT NOT NULL,
    checked INTEGER NOT NULL DEFAULT 0,      -- BOOLEAN
    position INTEGER NOT NULL DEFAULT 0,
    metadata TEXT NOT NULL DEFAULT '{}',      -- JSONB
    added_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    removed_at TEXT
);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_list_items_active ON list_items(list_id) WHERE removed_at IS NULL;
"#,
        r#"
CREATE TABLE IF NOT EXISTS emails_sent (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT UNIQUE NOT NULL,
    value TEXT NOT NULL DEFAULT (datetime('now'))
);
"#,
        r#"
CREATE TABLE IF NOT EXISTS llm_call_log (
    id INTEGER PRIMARY KEY,
    type TEXT NOT NULL DEFAULT 'background',
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    channel TEXT,
    tokens_input INTEGER NOT NULL DEFAULT 0,
    tokens_output INTEGER NOT NULL DEFAULT 0,
    tokens_cache_read INTEGER NOT NULL DEFAULT 0,
    tokens_cache_create INTEGER NOT NULL DEFAULT 0,
    tokens_thinking INTEGER NOT NULL DEFAULT 0,
    latency_ms INTEGER NOT NULL DEFAULT 0,
    prefill_ms REAL,                         -- NULL = provider reported no timing split; never 0-coerced
    decode_ms REAL,                          -- NULL = provider reported no timing split; never 0-coerced
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_llm_call_log_created
    ON llm_call_log (created_at);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_llm_call_log_channel
    ON llm_call_log (channel, id);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
