
CREATE TABLE IF NOT EXISTS auth_tokens (
    token_hash TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('access','refresh')),
    family TEXT NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    rotated_at TEXT,
    user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id)
);

CREATE INDEX IF NOT EXISTS idx_auth_tokens_family ON auth_tokens(family);
CREATE INDEX IF NOT EXISTS idx_auth_tokens_expires ON auth_tokens(expires_at);
CREATE INDEX IF NOT EXISTS idx_auth_tokens_user ON auth_tokens(user_id);

CREATE TABLE IF NOT EXISTS vault_config (
    id              INTEGER PRIMARY KEY,
    user_id         INTEGER NOT NULL DEFAULT 1 UNIQUE REFERENCES users(id) ON DELETE CASCADE,
    kdf_salt        BLOB    NOT NULL,
    kdf_algorithm   TEXT    NOT NULL DEFAULT 'pbkdf2_sha256',
    kdf_iterations  INTEGER NOT NULL DEFAULT 600000,
    wrapped_dek     BLOB    NOT NULL,
    dek_nonce       BLOB    NOT NULL,
    created_at      TEXT,
    updated_at      TEXT
);

CREATE TABLE IF NOT EXISTS vault_secrets (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    scope                 TEXT    NOT NULL,
    scope_ref             TEXT    NOT NULL,
    encrypted_value       BLOB    NOT NULL,
    nonce                 BLOB    NOT NULL,
    migrated_from_fernet  INTEGER DEFAULT 0,
    created_at            TEXT
);

CREATE INDEX IF NOT EXISTS idx_vault_secrets_scope     ON vault_secrets(scope);
CREATE INDEX IF NOT EXISTS idx_vault_secrets_scope_ref ON vault_secrets(scope, scope_ref);

CREATE TABLE IF NOT EXISTS tool_configs (
    id TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    tool_name TEXT NOT NULL,
    config_key TEXT NOT NULL,
    config_value TEXT NOT NULL,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now')),
    UNIQUE(user_id, tool_name, config_key)
);

CREATE INDEX IF NOT EXISTS idx_tool_configs_tool ON tool_configs(tool_name);

CREATE TABLE IF NOT EXISTS providers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,
    platform TEXT NOT NULL,
    model TEXT NOT NULL,
    host TEXT,
    api_key BLOB,
    dimensions INTEGER,
    timeout INTEGER DEFAULT 120,
    supports_vision INTEGER DEFAULT 0,
    image_limit INTEGER,
    context_window INTEGER,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_providers_name ON providers(name);
CREATE INDEX IF NOT EXISTS idx_providers_platform ON providers(platform);

CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT UNIQUE NOT NULL,
    value TEXT,
    value_type TEXT DEFAULT 'string',
    description TEXT,
    is_sensitive INTEGER NOT NULL DEFAULT 0,
    encrypted_value BLOB,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_settings_key ON settings(key);

INSERT OR IGNORE INTO settings (key, value_type, description, is_sensitive)
VALUES ('api_key', 'string', 'REST API authentication key (auto-generated on first startup if not set)', 1);

INSERT OR IGNORE INTO settings (key, value_type, description, is_sensitive)
VALUES ('selected_provider_id', 'int', 'ID of the active LLM provider used for all cognitive jobs', 0);

INSERT OR IGNORE INTO settings (key, value, value_type, description, is_sensitive)
VALUES ('deployment_domain', '', 'string', 'Public domain this deployment is served from; drives CORS (blank = same-origin only)', 0);

INSERT OR IGNORE INTO settings (key, value, value_type, description, is_sensitive)
VALUES ('ssl_enabled', 'false', 'boolean', 'Serve HTTPS using the uploaded certificate in the secure dir; also drives Secure session cookies', 0);

CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1,
    name TEXT,
    gender TEXT CHECK (gender IS NULL OR gender IN ('male','female')),
    dob TEXT,
    avatar TEXT NOT NULL DEFAULT 'a0',
    personality TEXT,
    theme TEXT NOT NULL DEFAULT 'system' CHECK (theme IN ('system','light','dark')),
    timezone TEXT,
    created_at TEXT DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS account_providers (
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider_id INTEGER NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, provider_id)
);

CREATE TABLE IF NOT EXISTS scheduled_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    message TEXT NOT NULL,
    start_at TEXT NOT NULL,
    cron_minute TEXT NOT NULL DEFAULT '*',
    cron_hour   TEXT NOT NULL DEFAULT '*',
    cron_dom    TEXT NOT NULL DEFAULT '*',
    cron_month  TEXT NOT NULL DEFAULT '*',
    cron_dow    TEXT NOT NULL DEFAULT '*',
    enabled INTEGER NOT NULL DEFAULT 1,
    channel TEXT,
    created_by_session TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_scheduled_items_enabled ON scheduled_items(enabled, start_at);
CREATE INDEX IF NOT EXISTS idx_scheduled_items_user ON scheduled_items(user_id);


CREATE TABLE IF NOT EXISTS lists (
    id TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    name TEXT NOT NULL,
    list_type TEXT NOT NULL DEFAULT 'checklist',
    metadata TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    deleted_at TEXT
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_lists_name_unique
    ON lists(user_id, name COLLATE NOCASE)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_lists_active ON lists(created_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_lists_user ON lists(user_id);

CREATE TABLE IF NOT EXISTS list_items (
    id TEXT PRIMARY KEY,
    list_id TEXT NOT NULL REFERENCES lists(id),
    content TEXT NOT NULL,
    checked INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL DEFAULT 0,
    metadata TEXT NOT NULL DEFAULT '{}',
    added_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    removed_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_list_items_active ON list_items(list_id) WHERE removed_at IS NULL;


CREATE TABLE IF NOT EXISTS emails_sent (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT UNIQUE NOT NULL,
    value TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY,
    applied_at TEXT DEFAULT (datetime('now'))
);

INSERT OR IGNORE INTO schema_version (version) VALUES (1);


CREATE TABLE IF NOT EXISTS database_lineage (
    version       TEXT PRIMARY KEY,
    source_file   TEXT,
    completed_at  TEXT NOT NULL,
    failed_tables TEXT NOT NULL DEFAULT ''
);

CREATE VIRTUAL TABLE IF NOT EXISTS scheduled_items_vec USING vec0(embedding float[768]);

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

CREATE INDEX IF NOT EXISTS idx_wrapper_tokens_hash
    ON wrapper_tokens(token_hash)
    WHERE revoked_at IS NULL;

CREATE TABLE IF NOT EXISTS llm_call_log (
    id INTEGER PRIMARY KEY,
    user_id INTEGER DEFAULT 1 REFERENCES users(id) ON DELETE SET NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    tokens_input INTEGER NOT NULL DEFAULT 0,
    tokens_output INTEGER NOT NULL DEFAULT 0,
    tokens_cache INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_llm_call_log_created
    ON llm_call_log (created_at);

CREATE INDEX IF NOT EXISTS idx_llm_call_log_user ON llm_call_log (user_id);

CREATE TABLE IF NOT EXISTS mcp_client_servers (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    host          TEXT NOT NULL,
    headers       TEXT NOT NULL DEFAULT '{}',
    enabled       INTEGER NOT NULL DEFAULT 1,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_mcp_client_servers_enabled
    ON mcp_client_servers(enabled);

CREATE TABLE IF NOT EXISTS projects (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id            INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    name               TEXT NOT NULL COLLATE NOCASE,
    colour             TEXT NOT NULL,
    summary            TEXT NOT NULL DEFAULT '',
    summary_through_id INTEGER NOT NULL DEFAULT 0,
    summary_pending_since TEXT,
    UNIQUE(user_id, name)
);

CREATE TABLE IF NOT EXISTS threads (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id  INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    channel  TEXT NOT NULL,
    turn_id  INTEGER NOT NULL,
    summary  TEXT,
    provider_id    INTEGER,
    thinking_level TEXT NOT NULL DEFAULT 'medium',
    archived       INTEGER NOT NULL DEFAULT 0,
    project_id     INTEGER,
    read_row_id    INTEGER,
    context_size   REAL CHECK (context_size IS NULL OR (context_size >= 0 AND context_size <= 1))
);

CREATE UNIQUE INDEX IF NOT EXISTS ux_threads_channel_turn ON threads(channel, turn_id);

CREATE INDEX IF NOT EXISTS idx_threads_user ON threads(user_id);

CREATE TABLE IF NOT EXISTS transcript (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    channel     TEXT NOT NULL,
    role        TEXT NOT NULL,
    content     TEXT NOT NULL,
    tool_call_id TEXT,
    tool_name   TEXT,
    internal    INTEGER DEFAULT 0,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    xml_migrated INTEGER NOT NULL DEFAULT 0,
    turn_id     INTEGER,
    settled     INTEGER NOT NULL DEFAULT 0,
    joined      INTEGER NOT NULL DEFAULT 0,
    thread_id   INTEGER REFERENCES threads(id),
    copied      INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_transcript_channel ON transcript(channel, created_at);
CREATE INDEX IF NOT EXISTS idx_transcript_channel_created_desc ON transcript(channel, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_transcript_channel_turn ON transcript(channel, turn_id);
CREATE INDEX IF NOT EXISTS idx_transcript_turn_starts ON transcript(channel, turn_id, id) WHERE (role = 'user' OR tool_call_id IS NOT NULL) AND joined = 0;

CREATE TABLE IF NOT EXISTS tool_calls (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    transcript_id INTEGER NOT NULL,
    tool_name     TEXT NOT NULL,
    params        TEXT DEFAULT '{}',
    result        TEXT DEFAULT '',
    summary       TEXT DEFAULT '',
    created_at    TEXT NOT NULL DEFAULT (datetime('now')),
    ended_at      TEXT,
    state         TEXT NOT NULL DEFAULT 'started'
                  CHECK (state IN ('started', 'done', 'error')),
    card          TEXT,
    FOREIGN KEY (transcript_id) REFERENCES transcript(id)
);

CREATE INDEX IF NOT EXISTS idx_tool_calls_transcript ON tool_calls(transcript_id);
CREATE INDEX IF NOT EXISTS idx_tool_calls_created ON tool_calls(created_at DESC);

CREATE TABLE IF NOT EXISTS compactions (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    channel             TEXT NOT NULL,
    opening_id          INTEGER,
    compacted_up_to_id  INTEGER,
    content             TEXT NOT NULL,
    created_at          TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS ix_compactions_scope ON compactions(channel, opening_id, id);

CREATE TABLE IF NOT EXISTS user_synthesis (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    version    INTEGER NOT NULL,
    content    TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);


CREATE TABLE IF NOT EXISTS transcript_files (
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    path          TEXT    NOT NULL,
    PRIMARY KEY (transcript_id, path)
);

CREATE TABLE IF NOT EXISTS voice_transcript (
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    file_path     TEXT,
    PRIMARY KEY (transcript_id)
);

CREATE TABLE IF NOT EXISTS plan_tasks (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    position      INTEGER NOT NULL,
    title         TEXT    NOT NULL,
    task          TEXT    NOT NULL,
    status        TEXT    NOT NULL DEFAULT 'todo'
                  CHECK (status IN ('todo', 'in_progress', 'done', 'cancelled')),
    UNIQUE (transcript_id, position)
);

CREATE TABLE IF NOT EXISTS goals (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    thread_id     INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
    transcript_id INTEGER REFERENCES transcript(id) ON DELETE SET NULL,
    name          TEXT    NOT NULL,
    description   TEXT    NOT NULL,
    status        TEXT    NOT NULL DEFAULT 'todo'
                  CHECK (status IN ('todo', 'in_progress', 'done', 'cancelled')),
    reviewed      INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT    NOT NULL DEFAULT (datetime('now')),
    updated_at    TEXT    NOT NULL DEFAULT (datetime('now')),
    started_at    TEXT,
    completed_at  TEXT
);
CREATE INDEX IF NOT EXISTS idx_goals_thread ON goals(thread_id);

CREATE TABLE IF NOT EXISTS agents (
    agent_id           INTEGER PRIMARY KEY AUTOINCREMENT,
    spawned_by_channel TEXT    NOT NULL,
    spawned_in_turn    INTEGER NOT NULL,
    type               TEXT    NOT NULL,
    prompt             TEXT    NOT NULL,
    status             TEXT    NOT NULL DEFAULT 'running'
                       CHECK (status IN ('running', 'done', 'cancelled', 'failed')),
    response_id        INTEGER REFERENCES transcript(id) ON DELETE SET NULL,
    turn_id            INTEGER NOT NULL,
    context_id         INTEGER REFERENCES transcript(id) ON DELETE SET NULL,
    model              TEXT
);

CREATE TABLE IF NOT EXISTS transcript_thinking (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    thinking_trace TEXT NOT NULL,
    duration_ms   INTEGER NOT NULL,
    tokens        INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_transcript_thinking_transcript ON transcript_thinking(transcript_id);

CREATE TABLE IF NOT EXISTS turn_executions (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    channel           TEXT NOT NULL,
    type              TEXT,
    turn_id           INTEGER NOT NULL,
    started_at        TEXT NOT NULL DEFAULT (datetime('now')),
    ended_at          TEXT,
    cancel_requested  INTEGER NOT NULL DEFAULT 0,
    state             TEXT NOT NULL DEFAULT 'working'
                      CHECK (state IN ('working', 'completed', 'cancelled', 'crashed')),
    stop_reason       TEXT,
    input_id          INTEGER
);

CREATE INDEX IF NOT EXISTS idx_turn_executions_open
    ON turn_executions(channel, turn_id) WHERE ended_at IS NULL;

CREATE TABLE IF NOT EXISTS message_queue (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id      INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    channel      TEXT    NOT NULL,
    role         TEXT    NOT NULL,
    thread_id    INTEGER NOT NULL DEFAULT 0,
    message      TEXT    NOT NULL,
    files        TEXT,
    tool_call_id INTEGER,
    origin       TEXT,
    response_id  INTEGER,
    time         TEXT    NOT NULL DEFAULT (datetime('now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_message_queue_key ON message_queue(channel, role, thread_id);

CREATE TABLE IF NOT EXISTS data_graph (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id           INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    kind              TEXT NOT NULL,
    key               TEXT NOT NULL,
    value             TEXT,
    storage_strength  REAL NOT NULL DEFAULT 0.5,
    retrieval_weight  REAL NOT NULL DEFAULT 1.0,
    salience_score    REAL NOT NULL DEFAULT 0.0,
    evidence_count    INTEGER NOT NULL DEFAULT 1,
    first_seen_at     TEXT NOT NULL DEFAULT (datetime('now')),
    last_confirmed_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_accessed_at  TEXT,
    source            TEXT,
    deleted_at        TEXT,
    active            INTEGER NOT NULL DEFAULT 1,
    indexed_at        TEXT DEFAULT NULL,
    valid_from        TEXT,
    valid_to          TEXT
);

CREATE INDEX IF NOT EXISTS idx_data_graph_user         ON data_graph(user_id);
CREATE INDEX IF NOT EXISTS idx_data_graph_kind         ON data_graph(kind);
CREATE INDEX IF NOT EXISTS idx_data_graph_key          ON data_graph(key);
CREATE INDEX IF NOT EXISTS idx_data_graph_retrieval    ON data_graph(retrieval_weight DESC);
CREATE INDEX IF NOT EXISTS idx_data_graph_active       ON data_graph(kind, active) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_data_graph_confirmed    ON data_graph(last_confirmed_at);
CREATE INDEX IF NOT EXISTS idx_data_graph_live         ON data_graph(kind) WHERE active = 1 AND valid_to IS NULL AND deleted_at IS NULL;

CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_fts USING fts5(
    key, value, kind,
    content='data_graph', content_rowid='rowid',
    tokenize='porter unicode61'
);

CREATE TABLE IF NOT EXISTS data_graph_edges (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    from_id          INTEGER NOT NULL REFERENCES data_graph(id) ON DELETE CASCADE,
    to_id            INTEGER NOT NULL REFERENCES data_graph(id) ON DELETE CASCADE,
    edge_type        TEXT NOT NULL DEFAULT 'related',
    strength         REAL NOT NULL DEFAULT 1.0,
    created_at       TEXT NOT NULL DEFAULT (datetime('now')),
    last_accessed_at TEXT,
    UNIQUE (from_id, to_id, edge_type)
);

CREATE INDEX IF NOT EXISTS idx_data_graph_edges_from ON data_graph_edges(from_id, edge_type);
CREATE INDEX IF NOT EXISTS idx_data_graph_edges_to   ON data_graph_edges(to_id, edge_type);

CREATE TABLE IF NOT EXISTS memories (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    happened_on TEXT NOT NULL,
    line        TEXT NOT NULL,
    body        TEXT NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at  TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_memories_user ON memories(user_id);

CREATE TABLE IF NOT EXISTS memory_keywords (
    memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    keyword   TEXT NOT NULL,
    PRIMARY KEY (memory_id, keyword)
);

CREATE INDEX IF NOT EXISTS idx_memory_keywords_keyword ON memory_keywords(keyword);

CREATE TABLE IF NOT EXISTS memory_links (
    from_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    to_id   INTEGER NOT NULL REFERENCES memories(id),
    PRIMARY KEY (from_id, to_id)
);

CREATE INDEX IF NOT EXISTS idx_memory_links_to ON memory_links(to_id);

CREATE TABLE IF NOT EXISTS policy (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    channel    TEXT NOT NULL,
    permission TEXT NOT NULL,
    setting    TEXT NOT NULL CHECK (setting IN ('internal', 'allow', 'ask', 'deny')),
    UNIQUE (user_id, channel, permission)
);

CREATE TABLE IF NOT EXISTS policy_blocked_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id),
    action_id TEXT NOT NULL,
    context TEXT NOT NULL,
    reason TEXT NOT NULL,
    params_json TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_policy_blocked_log_created ON policy_blocked_log(created_at DESC);

CREATE TABLE IF NOT EXISTS schema_migrations (
    key        TEXT PRIMARY KEY,
    outcome    TEXT NOT NULL CHECK (outcome IN ('applied', 'noop', 'sentinel')),
    applied_at TEXT NOT NULL DEFAULT (datetime('now'))
);
