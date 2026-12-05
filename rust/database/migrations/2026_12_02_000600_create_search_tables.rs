//! Search companions — 2 fts5 + 4 vec0, copied verbatim from `backend/schema.sql`.
//!
//! The live search companions: TWO fts5 tables and FOUR vec0 lanes.
//!
//! Decision 20 deleted the other three virtual tables `schema.sql` declares —
//! `episodes_fts` (zero read sites), `episodes_vec` (zero reads AND zero writes)
//! and `lists_vec` (written on every list create and rename, never searched) —
//! §12.19 has the read map. Their `CREATE VIRTUAL TABLE` statements are NOT
//! ported, and nothing in v2 may recreate them.
//!
//! Nothing here can be expressed with the schema builder, so it is raw SQL. That
//! is also why `vec0` has to be registered process-wide before the first
//! connection: see `src/db.rs`, which is the only thing that makes these two
//! `CREATE VIRTUAL TABLE … vec0` statements not fail with "no such module".
//!
//! Every one of these tables is a companion, not a source of truth. fts5 is
//! external-content (`content=…`), so SQLite stores postings plus shadow tables
//! and every MATCH must join back to the source by rowid (§12.19 fact 1). vec0
//! keys on the source rowid too, which is why `data_graph`, `memory_map` and
//! `scheduled_items` keep their INTEGER PRIMARY KEY, and why `episodes` — whose
//! id is TEXT — must never have its rowids rewritten.
//!
//! SPIKE 0a (§15.2) measured that BOTH kinds of virtual table are created inside a
//! migration transaction without error, so this file takes `&mut AnyTransaction`
//! like every other migration; the earlier "must run outside the transaction"
//! claim is withdrawn. The transaction is what rolls the companions back if a
//! later statement in this file fails.

// NOT ported, per decision 20 — kept here as a note so nobody "restores" them:
//   episodes_fts (schema.sql:52)
//   episodes_vec (schema.sql:309)
//   lists_vec (schema.sql:312)

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        // schema.sql:311 — vec0
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS scheduled_items_vec USING vec0(embedding float[768]);
"#,
        // schema.sql:722 — fts5
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_fts USING fts5(
    key, value, kind,
    content='data_graph', content_rowid='rowid',
    tokenize='porter unicode61'
);
"#,
        // schema.sql:728 — vec0
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_key_vec   USING vec0(embedding float[768]);
"#,
        // schema.sql:729 — vec0
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_value_vec USING vec0(embedding float[768]);
"#,
        // schema.sql:746 — fts5
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS memory_graph_fts USING fts5(
    subject, content='memory_graph', content_rowid='rowid'
);
"#,
        // schema.sql:771 — vec0
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS memory_map_cues_vec USING vec0(embedding float[768]);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
