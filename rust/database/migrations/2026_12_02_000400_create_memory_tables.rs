

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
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
        // Memory v4 — decision row 43 = B, 8 Dec. DDL below is verbatim from
        // rc-1.4.0 schema.sql (tip 27d0878a). The base trio (episodes,
        // memory_graph, memory_map), its 7 episodes indexes and every fts5/vec0
        // companion are NOT created: upstream deleted them (bug #11, closed) and
        // decision 20 already removed episodes_fts / episodes_vec / lists_vec.
        // No SQL data migration exists upstream — old rows become memories only via
        // the memory_conversion LLM job. Behaviour contract: plan/memory-tip-v4.md.
        r#"
CREATE TABLE IF NOT EXISTS memories (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    happened_on TEXT NOT NULL,
    line        TEXT NOT NULL,
    body        TEXT NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at  TEXT NOT NULL DEFAULT (datetime('now'))
);
"#,
        r#"
CREATE TABLE IF NOT EXISTS memory_keywords (
    memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    keyword   TEXT NOT NULL,
    PRIMARY KEY (memory_id, keyword)
);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_memory_keywords_keyword ON memory_keywords(keyword);
"#,
        r#"
CREATE TABLE IF NOT EXISTS memory_links (
    from_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    to_id   INTEGER NOT NULL REFERENCES memories(id),
    PRIMARY KEY (from_id, to_id)
);
"#,
        r#"
CREATE INDEX IF NOT EXISTS idx_memory_links_to ON memory_links(to_id);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
