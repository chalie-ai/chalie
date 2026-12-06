-- Chalie: Consolidated SQLite Schema
-- Replaces 44 PostgreSQL migration files with a single SQLite-dialect schema.
-- Uses: sqlite-vec for vector search, FTS5 for full-text search.
-- Conventions:
--   - JSONB → TEXT (store JSON as text)
--   - TEXT[] → TEXT (store as JSON array)
--   - SERIAL → INTEGER PRIMARY KEY AUTOINCREMENT
--   - TIMESTAMPTZ → TEXT (ISO-8601 strings)
--   - gen_random_uuid() → application-side uuid4()
--   - vector(768) → companion _vec virtual tables via sqlite-vec

-- ────────────────────────────────────────────────────────────────
-- EPISODES — narrative memory with decay
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS episodes (
    id TEXT PRIMARY KEY,
    gist TEXT NOT NULL,
    salience INTEGER NOT NULL CHECK (salience BETWEEN 1 AND 10),
    channel TEXT NOT NULL,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now')),
    last_accessed_at TEXT,
    access_count INTEGER DEFAULT 0,
    deleted_at TEXT,
    transcript_ids TEXT DEFAULT '[]',         -- JSONB: list of transcript.id values this episode covers
    transcript_id_start INTEGER,              -- lowest transcript.id in this episode's range
    transcript_id_end INTEGER,                -- highest transcript.id in this episode's range
    consolidated_from TEXT DEFAULT '[]',      -- JSONB: episode IDs this was consolidated from
    consolidated_into TEXT,                   -- back-pointer to super-episode id (UUID, FK-ish to episodes.id)
    retrieval_weight REAL DEFAULT 1.0,        -- current retrieval priority weight
    location_lat  REAL,
    location_lon  REAL,
    location_name TEXT,
    level INTEGER DEFAULT 0,                   -- hierarchy depth: 0=leaf, 1=super-episode, 2+=era digest
    last_relevant_at TEXT,                     -- timestamp of the last write-relevant event; drives absolute decay (backfilled on boot)
    tombstoned_at TEXT,                        -- set when an episode is tombstoned ahead of hard deletion (NULL = live)
    facts_extracted_at TEXT,                   -- fact-extraction backlog cursor; NULL = not yet processed by the worker
    indexed_at        TEXT DEFAULT NULL        -- when SearchExpanderService posted this row into episodes_fts; NULL = never indexed
);

CREATE INDEX IF NOT EXISTS idx_episodes_channel ON episodes(channel) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_episodes_composite ON episodes(channel, retrieval_weight DESC, created_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_episodes_transcript_range ON episodes(transcript_id_start, transcript_id_end);
CREATE INDEX IF NOT EXISTS idx_episodes_retrieval_weight ON episodes(retrieval_weight DESC);
CREATE INDEX IF NOT EXISTS idx_episodes_consolidated_into ON episodes(consolidated_into) WHERE consolidated_into IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_episodes_apex ON episodes(retrieval_weight DESC, created_at DESC) WHERE deleted_at IS NULL AND consolidated_into IS NULL;

-- FTS5 for full-text search on episodes (replaces GIN tsvector indexes).
-- content='episodes' and content_rowid='rowid' are intentionally repeated across
-- all fts5 tables — each table binds to its own source table by name. Not a
-- copy-paste error; SQLite FTS5 requires these per-table parameters.
CREATE VIRTUAL TABLE IF NOT EXISTS episodes_fts USING fts5(
    gist, content='episodes', content_rowid='rowid'
);

-- cortex_iterations removed — CortexIterationService not wired into runtime.

-- semantic_concepts, semantic_relationships removed — replaced by data_graph table.
-- semantic_schemas table removed — never used by any service.

-- procedural_memory removed — replaced by data_graph table.

-- knowledge table removed — all trait/concept/procedure storage routes through DataGraphService.

-- topics table removed — dropped by migration 035_channel_migration.sql

-- identity_vectors + identity_events removed — personality dimensions ripped out.

-- thread_exchanges table removed — dropped by migration 035_channel_migration.sql

-- ────────────────────────────────────────────────────────────────
-- AUTH SESSIONS — durable session storage (survives restarts)
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS auth_sessions (
    token TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires ON auth_sessions(expires_at);

-- ────────────────────────────────────────────────────────────────
-- VAULT — envelope-encryption key store
-- vault_config: singleton row (id MUST equal 1)
--   Holds all KDF parameters and the KEK-wrapped DEK used by
--   VaultService for AES-256-GCM envelope encryption.
-- vault_secrets: optional centralised secret store (reserved for
--   future use; not required by Phase 1).
-- ────────────────────────────────────────────────────────────────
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

-- ────────────────────────────────────────────────────────────────
-- TOOL CONFIGS — per-tool key-value configuration
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS tool_configs (
    id TEXT PRIMARY KEY,
    tool_name TEXT NOT NULL,
    config_key TEXT NOT NULL,
    config_value TEXT NOT NULL,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now')),
    UNIQUE(tool_name, config_key)
);

CREATE INDEX IF NOT EXISTS idx_tool_configs_tool ON tool_configs(tool_name);

-- ────────────────────────────────────────────────────────────────
-- PROVIDERS — LLM provider configuration
-- ────────────────────────────────────────────────────────────────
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

CREATE INDEX IF NOT EXISTS idx_providers_name ON providers(name);
CREATE INDEX IF NOT EXISTS idx_providers_platform ON providers(platform);

-- ────────────────────────────────────────────────────────────────
-- SETTINGS — application-wide configuration
-- ────────────────────────────────────────────────────────────────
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

CREATE INDEX IF NOT EXISTS idx_settings_key ON settings(key);

INSERT OR IGNORE INTO settings (key, value_type, description, is_sensitive)
VALUES ('api_key', 'string', 'REST API authentication key (auto-generated on first startup if not set)', 1);

INSERT OR IGNORE INTO settings (key, value_type, description, is_sensitive)
VALUES ('selected_provider_id', 'int', 'ID of the active LLM provider used for all cognitive jobs', 0);

INSERT OR IGNORE INTO settings (key, value, value_type, description, is_sensitive)
VALUES ('deployment_domain', '', 'string', 'Public domain this deployment is served from; drives CORS (blank = same-origin only)', 0);

INSERT OR IGNORE INTO settings (key, value, value_type, description, is_sensitive)
VALUES ('ssl_enabled', 'false', 'boolean', 'Serve HTTPS using the uploaded certificate in the secure dir; also drives Secure session cookies', 0);

-- ────────────────────────────────────────────────────────────────
-- MASTER ACCOUNT
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS master_account (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    created_at TEXT DEFAULT (datetime('now'))
);

-- ────────────────────────────────────────────────────────────────
-- SCHEDULED ITEMS
-- ────────────────────────────────────────────────────────────────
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
CREATE INDEX IF NOT EXISTS idx_scheduled_items_enabled ON scheduled_items(enabled, start_at);


-- ────────────────────────────────────────────────────────────────
-- LISTS
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS lists (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    list_type TEXT NOT NULL DEFAULT 'checklist',
    metadata TEXT NOT NULL DEFAULT '{}',      -- JSONB
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    deleted_at TEXT
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_lists_name_unique
    ON lists(name COLLATE NOCASE)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_lists_active ON lists(created_at DESC) WHERE deleted_at IS NULL;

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

CREATE INDEX IF NOT EXISTS idx_list_items_active ON list_items(list_id) WHERE removed_at IS NULL;

-- list_events + idx_list_events_list removed — list history was a pointless
-- LLM-facing feature.

-- tool_capability_profiles + idx_tcp_tool_name removed — profiles replaced
-- by abilities.sqlite (ability registry).

-- Note: a table that disappears from this schema simply stops existing — each
-- release builds a new database file from this schema and copies forward only
-- the tables both files share (VersionedDatabaseService).  No explicit DROP
-- statements needed here.  Past examples: cortex_iterations, persistent_tasks,
-- cognitive_reflexes, triage_calibration_events, document_chunks,
-- knowledge, knowledge_vec, knowledge_fts, scheduled_items_vec, lists_vec,
-- goals_vec, place_fingerprints, ambient_inferences, situation_states,
-- documents, watched_folders, transcript_docs, documents_fts, documents_vec.

-- ────────────────────────────────────────────────────────────────
-- EMAILS_SENT — ledger of outgoing messages sent via SMTP
-- Each row is a Message-ID stamped by ImapHandler.send_email (see
-- imap_handler.py); the value column holds the send timestamp
-- (UTC, filled by the column default). Cross-checking this table
-- against newly-fetched INBOX rows lets Chalie recognise its own
-- echoed send-backs as its own replies rather than fresh incoming
-- mail — the connected mailbox IS Chalie's address, so sends ring
-- back into INBOX untouched. Declared here, so every release's
-- database carries it; no migration required.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS emails_sent (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT UNIQUE NOT NULL,
    value TEXT NOT NULL DEFAULT (datetime('now'))
);

-- ────────────────────────────────────────────────────────────────
-- SCHEMA VERSION
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY,
    applied_at TEXT DEFAULT (datetime('now'))
);

INSERT OR IGNORE INTO schema_version (version) VALUES (1);

-- Schema SHAPE carries no version ledger — every release opens its own database
-- file, built from this file and filled by copying the previous release's data
-- forward (VersionedDatabaseService); database_lineage records that copy.
-- One-time DATA migrations are tracked separately: migrations/runner.py records
-- each step in the schema_migrations table declared at the end of this file.

-- ────────────────────────────────────────────────────────────────
-- DATABASE LINEAGE — how this file came to be
-- ────────────────────────────────────────────────────────────────
-- One row per release that provisioned this file (VersionedDatabaseService),
-- written as the LAST step of a provisioning: a file carrying the running
-- release's row is by definition complete, one without it died mid-copy and is
-- rebuilt. The rows copy forward like any other table, so a database states its
-- own upgrade history — which release built it, from which file, and which
-- tables (failed_tables, comma-separated) SQLite could not read across.
CREATE TABLE IF NOT EXISTS database_lineage (
    version       TEXT PRIMARY KEY,
    source_file   TEXT,
    completed_at  TEXT NOT NULL,
    failed_tables TEXT NOT NULL DEFAULT ''
);

-- ────────────────────────────────────────────────────────────────
-- WORLD STATE VECTOR TABLES — salience-based retrieval
-- ────────────────────────────────────────────────────────────────
CREATE VIRTUAL TABLE IF NOT EXISTS episodes_vec USING vec0(embedding float[768]);
-- tool_capability_profiles_vec removed — replaced by abilities.sqlite.
CREATE VIRTUAL TABLE IF NOT EXISTS scheduled_items_vec USING vec0(embedding float[768]);
CREATE VIRTUAL TABLE IF NOT EXISTS lists_vec USING vec0(embedding float[768]);

-- ────────────────────────────────────────────────────────────────
-- WRAPPER TOKENS — bearer auth for external programmatic access
-- ────────────────────────────────────────────────────────────────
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

-- ────────────────────────────────────────────────────────────────
-- LLM_CALL_LOG — per-call token usage and latency tracking
-- ────────────────────────────────────────────────────────────────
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

-- Every read of this table is a created_at range scan (the usage window, and
-- tokens-today); the `type` filter is optional, so a (type, created_at) index
-- could not serve the unfiltered case — its leading column would be
-- unconstrained. One index on the always-present predicate covers both.
CREATE INDEX IF NOT EXISTS idx_llm_call_log_created
    ON llm_call_log (created_at);
CREATE INDEX IF NOT EXISTS idx_llm_call_log_channel
    ON llm_call_log (channel, id);

-- ────────────────────────────────────────────────────────────────
-- MCP_CLIENT_SERVERS — outbound MCP client connections
--
-- Chalie connects OUT to remote MCP servers (inverse of the inbound
-- MCP server in mcp_server/server.py).  Each row represents one
-- configured remote server.
-- headers: JSON object of extra HTTP headers (e.g. Authorization).
-- ────────────────────────────────────────────────────────────────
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

-- ────────────────────────────────────────────────────────────────
-- PROJECTS — a per-thread label, for the person only: the model never
-- sees it. ``colour`` is a key into a fixed set of presets, never a CSS
-- value.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS projects (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    -- NOCASE so the person cannot hold "Work" and "work" as two labels: the
    -- UNIQUE index below rides this collation, so the collision is the
    -- database's call, not the endpoint's.
    name   TEXT NOT NULL UNIQUE COLLATE NOCASE,
    colour TEXT NOT NULL
);

-- ────────────────────────────────────────────────────────────────
-- THREADS — one row per conversation thread: a channel's turn. Every
-- transcript row the thread holds points at it. The transcript writer
-- creates it with the thread's first row.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS threads (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    channel  TEXT NOT NULL,
    turn_id  INTEGER NOT NULL,
    -- The thread's terse topical label, written once its first reply lands.
    -- NULL until then. Shown on the collapsed thread; no embedding, no
    -- search index.
    summary  TEXT,
    -- The model this thread's turns run on. NULL = the default model; a turn
    -- that falls back to the default (NULL, or a model no longer configured)
    -- stores the default's id here.
    provider_id    INTEGER,
    -- The thinking level this thread's turns run at: auto|medium|high.
    thinking_level TEXT NOT NULL DEFAULT 'auto',
    -- 1 = the user archived it: hidden from the thread list and listed only
    -- under Archived. A thread can't be archived while it is working, and an
    -- archived thread takes no new messages until it is restored.
    archived       INTEGER NOT NULL DEFAULT 0,
    -- The project the person files this thread under; NULL = uncategorised.
    project_id     INTEGER,
    -- The id of the newest transcript row the person had when they last opened
    -- this thread: anything above it is unread.
    read_row_id    INTEGER,
    -- What the last response this thread KEPT occupied of its model's context
    -- window, as a fraction of that window (0..1). The thread's only stored
    -- context reading — the window itself is never stored, and every kept
    -- response overwrites this one. NULL = no reading yet. Read at the start of
    -- a fresh exchange: above the MessageProcessor's pre-emptive threshold the
    -- thread is compacted before the model sees the new message.
    context_size   REAL CHECK (context_size IS NULL OR (context_size >= 0 AND context_size <= 1))
);

CREATE UNIQUE INDEX IF NOT EXISTS ux_threads_channel_turn ON threads(channel, turn_id);

-- ────────────────────────────────────────────────────────────────
-- TRANSCRIPT — persistent, channel-scoped conversation record
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS transcript (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    channel     TEXT NOT NULL,
    role        TEXT NOT NULL,
    content     TEXT NOT NULL,
    tool_call_id TEXT,
    tool_name   TEXT,
    internal    INTEGER DEFAULT 0,
    deliberation_score REAL,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    xml_migrated INTEGER NOT NULL DEFAULT 0,
    location_lat  REAL,
    location_lon  REAL,
    location_name TEXT,
    -- Per-channel monotonic turn counter. The single conversation
    -- boundary: every row written during one logical turn shares one turn_id,
    -- so context, act-trail and cancellation cleanup all key on (channel,
    -- turn_id) rather than a transcript row id. Nullable + no DEFAULT keeps rows
    -- copied forward from a release that predates it valid; the value is computed
    -- at insert time by transcript_service.
    turn_id     INTEGER,
    -- Positive settle flag: 1 only on the assistant row that ends an exchange
    -- (its last provider call: no tool calls and no joined message waiting).
    -- Written once at insert, never changed.
    settled     INTEGER NOT NULL DEFAULT 0,
    -- 1 on a user row sent into the turn while it was still working: the
    -- running exchange reads it at its next boundary instead of a new
    -- exchange opening for it.
    joined      INTEGER NOT NULL DEFAULT 0,
    -- The thread this row belongs to. NULL only on a row copied forward from
    -- a release that predates turns (its turn_id is NULL too).
    thread_id   INTEGER REFERENCES threads(id)
);

CREATE INDEX IF NOT EXISTS idx_transcript_channel ON transcript(channel, created_at);
CREATE INDEX IF NOT EXISTS idx_transcript_channel_created_desc ON transcript(channel, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_transcript_channel_turn ON transcript(channel, turn_id);

-- ────────────────────────────────────────────────────────────────
-- TOOL CALLS — audit log of every tool invocation per transcript turn
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS tool_calls (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    transcript_id INTEGER NOT NULL,
    tool_name     TEXT NOT NULL,
    params        TEXT DEFAULT '{}',
    result        TEXT DEFAULT '',
    -- The ability's act_summary — the one-line "what I'm doing" the single WS
    -- tool frame carries on its live pill. Persisting it lets the turn refetch
    -- re-render each tool chip's blue summary box instead of dropping it on reload.
    summary       TEXT DEFAULT '',
    created_at    TEXT NOT NULL DEFAULT (datetime('now')),
    -- When the call left execution (result written). NULL while state='started'.
    ended_at      TEXT,
    -- The call's lifecycle, STORED (never re-derived by parsing the result
    -- envelope): 'started' the instant the row opens (before invocation),
    -- 'done' on a successful/placeholder return, 'error' on a failure, denial,
    -- or pre-validation bounce. The single WS tool frame carries this verbatim.
    state         TEXT NOT NULL DEFAULT 'started'
                  CHECK (state IN ('started', 'done', 'error')),
    -- A tool call anchors ONLY to the transcript input row that drove it
    -- (transcript_id); its turn is derived by joining transcript on
    -- (channel, turn_id). An async / delegate re-entry writes its
    -- own input row but shares the turn_id, so the join still gathers the whole
    -- turn — no turn column is duplicated here.
    FOREIGN KEY (transcript_id) REFERENCES transcript(id)
);

CREATE INDEX IF NOT EXISTS idx_tool_calls_transcript ON tool_calls(transcript_id);
CREATE INDEX IF NOT EXISTS idx_tool_calls_created ON tool_calls(created_at DESC);

-- ────────────────────────────────────────────────────────────────
-- COMPACTIONS — the living checkpoint per conversation view, off the
-- transcript spine. A compaction is NOT a transcript row: keeping it
-- in its own table means firing one never moves a turn_id, so the
-- turn boundary stays stable across a mid-turn collapse.
--
-- One table, two scopes told apart by opening_id. A MAIN-view checkpoint
-- leaves opening_id empty and covers the spine; a FORK-view checkpoint sets
-- opening_id to its thread's opening transcript row id and covers that thread
-- only. Either way compacted_up_to_id is the transcript row id the checkpoint
-- folded up to, and the view's read drops its rows at or before it. No
-- foreign keys: once a thread's opening row is purged its checkpoint matches
-- no row and reads as gone. A row with no compacted_up_to_id is one the
-- upgrade could not match to a transcript row (its thread has no rows), and
-- it is never read.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS compactions (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    channel             TEXT NOT NULL,
    opening_id          INTEGER,
    compacted_up_to_id  INTEGER,
    content             TEXT NOT NULL,
    created_at          TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS ix_compactions_scope ON compactions(channel, opening_id, id);

-- ────────────────────────────────────────────────────────────────
-- USER SYNTHESIS — versioned append-only user profile summary
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS user_synthesis (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    version    INTEGER NOT NULL,
    content    TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);


-- ────────────────────────────────────────────────────────────────
-- TRANSCRIPT FILES — filepath-keyed attachment link.
-- One row per attachment: the transcript turn that owns it plus the
-- file's stored path RELATIVE to FileMapperService.get_documents_path().
-- Composite PK dedups; transcript delete cascades the link.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS transcript_files (
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    path          TEXT    NOT NULL,
    PRIMARY KEY (transcript_id, path)
);

-- Pre-synthesized speech for settled assistant rows. file_path NULL means
-- synthesis failed after all attempts — the row persists the failed state.
CREATE TABLE IF NOT EXISTS voice_transcript (
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    file_path     TEXT,
    PRIMARY KEY (transcript_id)
);

-- ────────────────────────────────────────────────────────────────
-- PLAN TASKS — the plan the agent keeps while it works one message.
-- One row per task, keyed by the message's input (user) transcript row;
-- position is the 1-based task number the model refers to. Read into the
-- model's context only while that message's exchange is working;
-- transcript delete cascades.
-- ────────────────────────────────────────────────────────────────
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

-- ────────────────────────────────────────────────────────────────
-- AGENTS — one row per subagent spawned, by any caller. agent_id is the
-- number the model uses for it; type is the spawn tool's name, and the
-- subagent runs on a channel of its own, delegate:<type>:<agent_id>, its
-- current turn there being turn_id: its spawn turn, then each turn a message
-- opens on it.
-- spawned_by_channel / spawned_in_turn name the caller's turn; prompt is the
-- plain task it wrote. status leaves 'running' once per turn, when that turn
-- ends: 'waiting' when it completed with a delivered message_parent as its
-- last tool call (it asked its caller and stopped for the reply), 'done'
-- when it completed any other way, 'cancelled' or 'failed' when it was stopped or
-- crashed. An agent leaves 'waiting' when a message to it opens its next
-- turn, which sets it running again, as it does for a 'done' one; a stop
-- ends it 'cancelled' from any status. response_id is the row its latest
-- turn ended on: the final reply when that turn ended 'done' or 'waiting',
-- the turn's last row when it ended 'cancelled' or 'failed'. The retention
-- sweep may delete that row; the agent is still kept, so its reference is
-- cleared rather than the agent deleted with it.
-- context_id is the first row of the caller's turn, its input row: the
-- subagent's first turn reads it, by this id, as the context of its task.
-- It is NULL when the caller's turn wrote no input row (a hidden-input
-- turn), and that first turn then reads its task with no context.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS agents (
    agent_id           INTEGER PRIMARY KEY AUTOINCREMENT,
    spawned_by_channel TEXT    NOT NULL,
    spawned_in_turn    INTEGER NOT NULL,
    type               TEXT    NOT NULL,
    prompt             TEXT    NOT NULL,
    status             TEXT    NOT NULL DEFAULT 'running'
                       CHECK (status IN ('running', 'waiting', 'done', 'cancelled', 'failed')),
    response_id        INTEGER REFERENCES transcript(id) ON DELETE SET NULL,
    turn_id            INTEGER NOT NULL,
    context_id         INTEGER REFERENCES transcript(id) ON DELETE SET NULL
);

-- ────────────────────────────────────────────────────────────────
-- TRANSCRIPT THINKING — chain-of-thought traces per transcript anchor
-- Multiple rows per transcript_id are expected (one per thinking pass).
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS transcript_thinking (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    thinking_trace TEXT NOT NULL,
    duration_ms   INTEGER NOT NULL,
    tokens        INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_transcript_thinking_transcript ON transcript_thinking(transcript_id);

-- ────────────────────────────────────────────────────────────────
-- TURN EXECUTIONS — DB-backed lifecycle of one MessageProcessor turn.
-- Opened (state='working') the instant a turn's constructor resolves its
-- turn_id, before any LLM call, so DELETE /api/thread/<turn_id> can flip
-- cancel_requested on a row that outlives the in-memory MessageProcessor —
-- no process-local registry to lose on a worker restart or miss across a
-- request boundary. cancel_requested (the ask) and state (the outcome) are
-- separate facts: a cancel that arrives after the turn already crashed
-- leaves state='crashed' with cancel_requested=1 — the two never collide.
-- ────────────────────────────────────────────────────────────────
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
    -- The transcript row id of the input this execution was opened for; NULL
    -- when the turn wrote none (a hidden-input opener). No foreign key.
    input_id          INTEGER
);

-- Serves both DELETE /api/thread/<turn_id>'s point lookup (this channel's
-- turn_id, open rows only — turn_id is a per-channel monotonic counter, not
-- globally unique, so channel leads the key) and the boot sweep's full scan
-- of rows a killed process left open — the same "still working" shape either
-- caller needs.
CREATE INDEX IF NOT EXISTS idx_turn_executions_open
    ON turn_executions(channel, turn_id) WHERE ended_at IS NULL;

-- ────────────────────────────────────────────────────────────────
-- MESSAGE QUEUE — every message a person or an agent sends waits here
-- while its lane is busy. role is who sent it ('user' for the person, a
-- subagent's own channel for a subagent); thread_id 0 is the main lane
-- (a fresh message), X is a reply into thread X. One row per
-- (channel, role, thread_id): a second message from the same sender into
-- the same lane is appended to the waiting one. files is a JSON list of
-- documents-relative paths. hidden marks a message whose turn opens with no
-- input row (a hidden-input turn); the pending read never lists it.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS message_queue (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    channel      TEXT    NOT NULL,
    role         TEXT    NOT NULL,
    thread_id    INTEGER NOT NULL DEFAULT 0,
    message      TEXT    NOT NULL,
    files        TEXT,
    tool_call_id INTEGER,
    origin       TEXT,
    response_id  INTEGER,
    hidden       INTEGER NOT NULL DEFAULT 0,
    time         TEXT    NOT NULL DEFAULT (datetime('now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_message_queue_key ON message_queue(channel, role, thread_id);

-- ────────────────────────────────────────────────────────────────
-- DATA GRAPH — research-informed knowledge graph (replaces knowledge)
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS data_graph (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    -- CHECK constraint removed: Python validates kind via the vertical models'
    -- KIND ClassVars (models/data_graph.py). Restorable now that each release
    -- builds its own file — a rejected row would fail its table's copy (v0.5.0 TODO).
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
    indexed_at        TEXT DEFAULT NULL,       -- when SearchExpanderService posted this row into data_graph_fts; NULL = never indexed
    valid_from        TEXT,                    -- bi-temporal start: when the fact became true (backfilled on boot)
    valid_to          TEXT                     -- bi-temporal end: when the fact was superseded (NULL = live fact)
);

CREATE INDEX IF NOT EXISTS idx_data_graph_kind         ON data_graph(kind);
CREATE INDEX IF NOT EXISTS idx_data_graph_key          ON data_graph(key);
CREATE INDEX IF NOT EXISTS idx_data_graph_retrieval    ON data_graph(retrieval_weight DESC);
CREATE INDEX IF NOT EXISTS idx_data_graph_active       ON data_graph(kind, active) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_data_graph_confirmed    ON data_graph(last_confirmed_at);
CREATE INDEX IF NOT EXISTS idx_data_graph_live         ON data_graph(kind) WHERE active = 1 AND valid_to IS NULL AND deleted_at IS NULL;

-- FTS5 for data_graph search. tokenize='porter unicode61' enables stemming for
-- better recall on natural-language queries. content_rowid='rowid' is
-- intentionally the same literal as in episodes_fts.
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_fts USING fts5(
    key, value, kind,
    content='data_graph', content_rowid='rowid',
    tokenize='porter unicode61'
);

CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_key_vec   USING vec0(embedding float[768]);
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_value_vec USING vec0(embedding float[768]);

-- ────────────────────────────────────────────────────────────────
-- MEMORY GRAPH — subject-keyed living facts (Memory v3)
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS memory_graph (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at        TEXT NOT NULL DEFAULT (datetime('now')),
    last_updated_at   TEXT NOT NULL DEFAULT (datetime('now')),
    subject           TEXT NOT NULL UNIQUE,
    contents          TEXT NOT NULL,
    sourced_from      TEXT NOT NULL DEFAULT '[]',
    indexed_at        TEXT
);

CREATE INDEX IF NOT EXISTS idx_memory_graph_subject ON memory_graph(subject);

CREATE VIRTUAL TABLE IF NOT EXISTS memory_graph_fts USING fts5(
    subject, content='memory_graph', content_rowid='rowid'
);

-- ────────────────────────────────────────────────────────────────
-- MEMORY MAP — episodic lineage searched by situational cues (Memory v3)
-- ────────────────────────────────────────────────────────────────
-- `source` is the one-sentence origin of the episode, rendered on recall.
-- `cues` is the comma-joined situational tag set — the ONLY indexed column,
-- never rendered and never shown back to a model.
CREATE TABLE IF NOT EXISTS memory_map (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at   TEXT NOT NULL DEFAULT (datetime('now')),
    generated_at TEXT NOT NULL DEFAULT (datetime('now')),
    contents     TEXT NOT NULL,
    source       TEXT NOT NULL DEFAULT '',
    cues         TEXT NOT NULL DEFAULT '',
    derived_from TEXT NOT NULL DEFAULT '[]',
    sourced_from TEXT NOT NULL DEFAULT '[]',
    iteration    INTEGER NOT NULL DEFAULT 1,
    indexed_at   TEXT
);

CREATE INDEX IF NOT EXISTS idx_memory_map_iteration ON memory_map(iteration DESC);

CREATE VIRTUAL TABLE IF NOT EXISTS memory_map_cues_vec USING vec0(embedding float[768]);

-- ────────────────────────────────────────────────────────────────
-- DATA GRAPH EDGES — typed join table for graph traversal
-- ────────────────────────────────────────────────────────────────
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

-- ────────────────────────────────────────────────────────────────
-- MEMORIES — keyword-indexed memory store: one terse dated ``line`` plus its
-- ``body``, indexed by keyword rows and walked between memories by ``[[id]]``
-- links (replaces the memory_graph / memory_map pair).
-- ``happened_on`` is a 'YYYY-MM-DD' date so ordering and range filters stay
-- lexicographic. ``memory_links.to_id`` deliberately carries NO ON DELETE
-- CASCADE: with the ``PRAGMA foreign_keys=ON`` every app connection opens with,
-- a memory that another one still links to cannot be deleted.
-- ────────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS memories (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    happened_on TEXT NOT NULL,                      -- YYYY-MM-DD
    line        TEXT NOT NULL,
    body        TEXT NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at  TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS memory_keywords (
    memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    keyword   TEXT NOT NULL,                        -- normalised by the writer (lowercase, whitespace collapsed)
    PRIMARY KEY (memory_id, keyword)
);

CREATE INDEX IF NOT EXISTS idx_memory_keywords_keyword ON memory_keywords(keyword);

CREATE TABLE IF NOT EXISTS memory_links (
    from_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    to_id   INTEGER NOT NULL REFERENCES memories(id), -- no cascade: a still-linked memory cannot be deleted
    PRIMARY KEY (from_id, to_id)
);

CREATE INDEX IF NOT EXISTS idx_memory_links_to ON memory_links(to_id);

-- ============================================================================
-- POLICY — per-action permission control (allow / ask / deny).
-- ============================================================================
CREATE TABLE IF NOT EXISTS policy (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    channel    TEXT NOT NULL,
    permission TEXT NOT NULL,
    setting    TEXT NOT NULL CHECK (setting IN ('internal', 'allow', 'ask', 'deny')),
    UNIQUE (channel, permission)
);

CREATE TABLE IF NOT EXISTS policy_blocked_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    action_id TEXT NOT NULL,
    context TEXT NOT NULL,
    reason TEXT NOT NULL,
    params_json TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_policy_blocked_log_created ON policy_blocked_log(created_at DESC);

-- ============================================================================
-- SCHEMA MIGRATIONS — run-once ledger for the startup migration runner.
-- ============================================================================
-- One row per migration step (migrations/runner.py), written the first boot
-- that resolves it. outcome: 'applied' (the migration executed), 'noop' (its
-- needed() check found the database already in target shape — e.g. a fresh
-- install), 'sentinel' (imported from a pre-ledger `.<key>.done` boot sentinel
-- file). Living inside the database, the ledger travels with it through
-- snapshot export/restore. Deleting a row re-arms that step for the next boot;
-- destructive steps still re-check needed() before running.
CREATE TABLE IF NOT EXISTS schema_migrations (
    key        TEXT PRIMARY KEY,
    outcome    TEXT NOT NULL CHECK (outcome IN ('applied', 'noop', 'sentinel')),
    applied_at TEXT NOT NULL DEFAULT (datetime('now'))
);
