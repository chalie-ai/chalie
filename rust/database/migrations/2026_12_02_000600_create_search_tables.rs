

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const STATEMENTS: &[&str] = &[
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS scheduled_items_vec USING vec0(embedding float[768]);
"#,
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_fts USING fts5(
    key, value, kind,
    content='data_graph', content_rowid='rowid',
    tokenize='porter unicode61'
);
"#,
        // Decision A, 8 Dec: data_graph_key_vec, data_graph_value_vec and
        // memory_map_cues_vec are not created, and memory_graph_fts goes with the
        // memory trio (see 000400). Upstream rc-1.4.0 deleted all of them — written
        // but never searched; bug dylangrech92/chalie-issues#11, closed. Do not
        // re-add without a reader. Tip census: plan/memory-tip-v4.md section 0.
        // sqlite-vec stays registered in src/db.rs for scheduled_items_vec alone.
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
