//! `memory_map` — one map row, episodic lineage searched by situational cues
//! (`2026_12_02_000400_create_memory_tables.rs:153`).
//! v1: `backend/models/memory_map.py` (216 lines, 5 raw-SQL statements).
//!
//! `cues` IS NOT JSON, AND THE DEFAULT IS WHY
//! ------------------------------------------
//! `cues TEXT NOT NULL DEFAULT ''`, and v1 writes `", ".join(params.cues)`
//! (`abilities/save_map.py:83`) — a comma-separated tag list, not an array. Its default is
//! `''`, which no JSON decoder accepts, so typing it `db::Json` would make every row that
//! omitted the column a QUERY error rather than an empty row. `String`, and the same
//! reasoning `super::data_graph` records for `value`.
//!
//! `derived_from` and `sourced_from` ARE JSON
//! ------------------------------------------
//! Both `TEXT NOT NULL DEFAULT '[]'`, both written with `json.dumps` over integer ids —
//! `derived_from` of parent map ids, `sourced_from` of transcript ids
//! (`save_map.py:83-88`, and `memory_map.py:60-62` forces `"[]"` when a caller leaves the
//! attribute unset, so the empty-string case cannot arise). `db::Json<Vec<i64>>`
//! round-trips over the plain TEXT column, the probe `super::memory_graph` records.
//!
//! `generated_at` is a second create-time stamp that is NOT named `created_at`, so the
//! framework does not maintain it: v1 sets it equal to `created_at` in `save()`
//! (`memory_map.py:80-82`) and v2's writes must do the same. `indexed_at` is nullable with
//! no default at all, so it carries neither `#[default]` nor a stamp.
//!
//! The `memory_map_cues_vec` virtual table over this column is `vec0`, not a model — see
//! `2026_12_02_000400_create_memory_tables.rs` and `crate::db::register`.

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "memory_map")]
pub struct MemoryMap {
    pub id: i64,
    pub created_at: Timestamp,
    /// `TEXT NOT NULL DEFAULT (datetime('now'))`, but not a managed name: the writer sets
    /// it, as v1's `save()` does.
    #[default]
    pub generated_at: Timestamp,
    pub contents: String,
    #[default]
    pub source: String,
    /// Comma-separated tags, `DEFAULT ''` — see the header: not JSON, and not `db::Json`.
    #[default]
    pub cues: String,
    /// JSON array of parent map ids in a TEXT column, default `'[]'`.
    #[default]
    pub derived_from: db::Json<Vec<i64>>,
    /// JSON array of transcript ids in a TEXT column, default `'[]'`.
    #[default]
    pub sourced_from: db::Json<Vec<i64>>,
    #[default]
    pub iteration: i64,
    pub indexed_at: Option<Timestamp>,
}
