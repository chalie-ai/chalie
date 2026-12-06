//! `data_graph` — the typed fact store (`backend/schema.sql:689`).
//!
//! Two things this table is NOT, and the schema says so:
//!
//! * `kind` has no `CHECK`. v1 removed it deliberately — the DDL carries the comment
//!   "CHECK constraint removed: Python validates kind via the vertical models' KIND
//!   ClassVars" — so `kind` is a `String` here, not an `Enum`. Adding one would be
//!   inventing a constraint the database does not have and would reject rows v1 wrote.
//!   `policy.setting` is the opposite case: it has a `CHECK`, so it becomes an enum.
//! * there is no JSON column. `value` is `TEXT`, and v1 writes plain sentences into it
//!   ("quokka tessellation"), which is exactly what `tests/pass_1a_acceptance.rs`
//!   inserts for its FTS probe. Typing it `db::Json` would make those rows unreadable:
//!   the JSON decode of a bare sentence is an error, not a fallback. `value` therefore
//!   stays `Option<String>`, and `tests/pass_2_models.rs` shows the failure rather
//!   than inventing a codec to hide it.
//!
//! `first_seen_at`, `last_confirmed_at`, `last_accessed_at`, `valid_from`, `valid_to`
//! and `deleted_at` are not `created_at`/`updated_at`, so the framework's timestamp
//! machinery leaves them alone: they are ordinary columns, and `#[default]` marks the
//! two that carry `DEFAULT (datetime('now'))`.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "data_graph")]
pub struct DataGraph {
    pub id: i64,
    pub kind: String,
    pub key: String,
    pub value: Option<String>,
    #[default]
    pub storage_strength: f64,
    #[default]
    pub retrieval_weight: f64,
    #[default]
    pub salience_score: f64,
    #[default]
    pub evidence_count: i64,
    #[default]
    pub first_seen_at: Timestamp,
    #[default]
    pub last_confirmed_at: Timestamp,
    pub last_accessed_at: Option<Timestamp>,
    pub source: Option<String>,
    pub deleted_at: Option<Timestamp>,
    #[default]
    pub active: bool,
    pub indexed_at: Option<Timestamp>,
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
}
