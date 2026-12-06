
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        r#"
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
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_episodes_channel ON episodes(channel) WHERE deleted_at IS NULL;
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_episodes_composite ON episodes(channel, retrieval_weight DESC, created_at DESC) WHERE deleted_at IS NULL;
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_episodes_transcript_range ON episodes(transcript_id_start, transcript_id_end);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_episodes_retrieval_weight ON episodes(retrieval_weight DESC);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_episodes_consolidated_into ON episodes(consolidated_into) WHERE consolidated_into IS NOT NULL;
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_episodes_apex ON episodes(retrieval_weight DESC, created_at DESC) WHERE deleted_at IS NULL AND consolidated_into IS NULL;
"#,
        r#"
CREATE TABLE IF NOT EXISTS user_synthesis (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    version    INTEGER NOT NULL,
    content    TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#,
        r#"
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
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_kind         ON data_graph(kind);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_key          ON data_graph(key);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_retrieval    ON data_graph(retrieval_weight DESC);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_active       ON data_graph(kind, active) WHERE deleted_at IS NULL;
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_confirmed    ON data_graph(last_confirmed_at);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_live         ON data_graph(kind) WHERE active = 1 AND valid_to IS NULL AND deleted_at IS NULL;
"#,
        r#"
CREATE TABLE IF NOT EXISTS memory_graph (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at        TEXT NOT NULL DEFAULT (datetime('now')),
    last_updated_at   TEXT NOT NULL DEFAULT (datetime('now')),
    subject           TEXT NOT NULL UNIQUE,
    contents          TEXT NOT NULL,
    sourced_from      TEXT NOT NULL DEFAULT '[]',
    indexed_at        TEXT
);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_memory_graph_subject ON memory_graph(subject);
"#,
        r#"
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
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_memory_map_iteration ON memory_map(iteration DESC);
"#,
        r#"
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
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_edges_from ON data_graph_edges(from_id, edge_type);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_data_graph_edges_to   ON data_graph_edges(to_id, edge_type);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
