//! conversation — 21 statements, copied verbatim from `backend/schema.sql`.
//!
//! The conversation store: threads, transcript, and the turn machinery.
//!
//! One composite primary key kept verbatim — `voice_transcript (transcript_id)` —
//! and four `CHECK` state machines. `transcript_files` is the single deliberate
//! divergence from `schema.sql` in this repo: v1's composite PRIMARY KEY is a
//! surrogate `id` plus `UNIQUE (transcript_id, path)` here, because laravel-rust
//! 0.2.0 cannot model a composite key (see the statement's own comment, and the
//! decision recorded 6 Dec 2026).
//! (`tool_calls.state`, `plan_tasks.status`, `agents.status`,
//! `turn_executions.state`) are the SQLite constructs the schema builder cannot
//! emit verbatim, which is why this whole group is raw SQL (§6.3 items 4 and 5).
//! `idx_turn_executions_open` is a partial index (§6.3 item 2).

use laravel::db::AnyTransaction;

/// Every statement below is SQLite as `schema.sql` writes it. The schema builder is
/// not used anywhere in this file: partial indexes, `CHECK` state machines,
/// `COLLATE NOCASE` unique names, composite primary keys and `datetime('now')`
/// defaults are all inexpressible in it, and §6.3 settles that fidelity to
/// `schema.sql` beats builder purity.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        // schema.sql:401 — table
        r#"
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
    read_row_id    INTEGER
);
"#,
        // schema.sql:426 — index on threads
        r#"
CREATE UNIQUE INDEX IF NOT EXISTS ux_threads_channel_turn ON threads(channel, turn_id);
"#,
        // schema.sql:431 — table
        r#"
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
"#,
        // schema.sql:465 — index on transcript
        r#"
CREATE INDEX IF NOT EXISTS idx_transcript_channel ON transcript(channel, created_at);
"#,
        // schema.sql:466 — index on transcript
        r#"
CREATE INDEX IF NOT EXISTS idx_transcript_channel_created_desc ON transcript(channel, created_at DESC);
"#,
        // schema.sql:467 — index on transcript
        r#"
CREATE INDEX IF NOT EXISTS idx_transcript_channel_turn ON transcript(channel, turn_id);
"#,
        // schema.sql:472 — table
        r#"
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
"#,
        // schema.sql:499 — index on tool_calls
        r#"
CREATE INDEX IF NOT EXISTS idx_tool_calls_transcript ON tool_calls(transcript_id);
"#,
        // schema.sql:500 — index on tool_calls
        r#"
CREATE INDEX IF NOT EXISTS idx_tool_calls_created ON tool_calls(created_at DESC);
"#,
        // schema.sql:518 — table
        r#"
CREATE TABLE IF NOT EXISTS compactions (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    channel             TEXT NOT NULL,
    opening_id          INTEGER,
    compacted_up_to_id  INTEGER,
    content             TEXT NOT NULL,
    created_at          TEXT NOT NULL DEFAULT (datetime('now'))
);
"#,
        // schema.sql:526 — index on compactions
        r#"
CREATE INDEX IF NOT EXISTS ix_compactions_scope ON compactions(channel, opening_id, id);
"#,
        // schema.sql:545 — table, with one deliberate divergence (decision, 6 Dec
        // 2026): v1's `PRIMARY KEY (transcript_id, path)` becomes a surrogate
        // `id INTEGER PRIMARY KEY AUTOINCREMENT` plus `UNIQUE (transcript_id, path)`.
        // laravel-rust 0.2.0 cannot model a composite key (`model-macros-0.2.0/src/
        // model.rs:1482` refuses a second `#[key]`), and keying the model on the
        // implicit rowid fails at runtime with `no column found for name: rowid`.
        // Uniqueness, the ON DELETE CASCADE, insert-or-ignore re-link behaviour and the
        // `transcript_id` index prefix are all unchanged. The table is in use: written
        // at `controllers/message_processor.py:820`, read at
        // `services/turn_serializer_service.py:106,119` to re-render attachments.
        r#"
CREATE TABLE IF NOT EXISTS transcript_files (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    path          TEXT    NOT NULL,
    UNIQUE (transcript_id, path)
);
"#,
        // schema.sql:553 — table
        r#"
CREATE TABLE IF NOT EXISTS voice_transcript (
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    file_path     TEXT,
    PRIMARY KEY (transcript_id)
);
"#,
        // schema.sql:566 — table
        r#"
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
"#,
        // schema.sql:600 — table
        r#"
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
"#,
        // schema.sql:617 — table
        r#"
CREATE TABLE IF NOT EXISTS transcript_thinking (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    transcript_id INTEGER NOT NULL REFERENCES transcript(id) ON DELETE CASCADE,
    thinking_trace TEXT NOT NULL,
    duration_ms   INTEGER NOT NULL,
    tokens        INTEGER NOT NULL
);
"#,
        // schema.sql:625 — index on transcript_thinking
        r#"
CREATE INDEX IF NOT EXISTS idx_transcript_thinking_transcript ON transcript_thinking(transcript_id);
"#,
        // schema.sql:637 — table
        r#"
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
"#,
        // schema.sql:658 — index on turn_executions
        r#"
CREATE INDEX IF NOT EXISTS idx_turn_executions_open
    ON turn_executions(channel, turn_id) WHERE ended_at IS NULL;
"#,
        // schema.sql:671 — table
        r#"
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
"#,
        // schema.sql:684 — index on message_queue
        r#"
CREATE UNIQUE INDEX IF NOT EXISTS idx_message_queue_key ON message_queue(channel, role, thread_id);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
