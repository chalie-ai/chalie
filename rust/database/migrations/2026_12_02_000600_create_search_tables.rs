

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
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_key_vec   USING vec0(embedding float[768]);
"#,
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS data_graph_value_vec USING vec0(embedding float[768]);
"#,
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS memory_graph_fts USING fts5(
    subject, content='memory_graph', content_rowid='rowid'
);
"#,
        r#"
CREATE VIRTUAL TABLE IF NOT EXISTS memory_map_cues_vec USING vec0(embedding float[768]);
"#,
    ];

    for statement in STATEMENTS {
        tx.query(*statement).statement().await?;
    }

    Ok(())
}
