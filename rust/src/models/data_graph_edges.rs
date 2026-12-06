//! `data_graph_edges` — a typed edge between two `data_graph` facts
//! (`2026_12_02_000400_create_memory_tables.rs:175`).
//! v1: `backend/models/data_graph.py` (258 lines, 4 raw-SQL statements) — the edge half
//! of that file; v1 has no separate edge class.
//!
//! `edge_type` is `TEXT NOT NULL DEFAULT 'related'` with NO CHECK, so it stays a
//! `String`: v1 writes whatever the writing ability names, and an `Enum` here would
//! reject rows the database always allowed. `UNIQUE (from_id, to_id, edge_type)` is the
//! table's business key, but it is composite and `#[model]` refuses a second `#[key]`
//! (`laravel-rust-model-macros-0.2.0/src/model.rs:1482`), so the surrogate `id` is the
//! model key and dedupe rides the DDL constraint — the same resolution
//! `super::transcript_file` documents.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "data_graph_edges")]
pub struct DataGraphEdge {
    pub id: i64,
    pub from_id: i64,
    pub to_id: i64,
    #[default]
    pub edge_type: String,
    #[default]
    pub strength: f64,
    pub created_at: Timestamp,
    pub last_accessed_at: Option<Timestamp>,
}
