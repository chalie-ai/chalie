//! `memory_graph` — subject/contents facts (`backend/schema.sql:734`).
//!
//! `sourced_from` is `TEXT NOT NULL DEFAULT '[]'`, i.e. JSON in a plain TEXT column.
//! Pass 1A's migrations declare it as TEXT — `table.json()` appears nowhere — because
//! the DDL is `schema.sql` verbatim. PROBE RESULT: `db::Json<T>` round-trips over a
//! TEXT column (the SQLite driver encodes `Json` as text and decodes it by parsing),
//! so the field is typed as JSON rather than carried as an unparsed `String`.
//!
//! The catch, and it is a real one: the column type is the column's contract, not the
//! model's. Any row whose `sourced_from` is not valid JSON — v1 wrote `'[]'` and `''`
//! in different places — fails to DECODE, and the failure is a query error, not a
//! `None`. `tests/pass_2_models.rs` pins both halves.
//!
//! `last_updated_at` is not named `updated_at`, so the framework's automatic
//! `updated_at` touch does not apply to it: v1's services set it in the update, and so
//! must v2's writes. `#[default]` covers the `DEFAULT (datetime('now'))` on create.

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "memory_graph")]
pub struct MemoryGraph {
    pub id: i64,
    pub created_at: Timestamp,
    #[default]
    pub last_updated_at: Timestamp,
    pub subject: String,
    pub contents: String,
    /// JSON array in a TEXT column.
    #[default]
    pub sourced_from: db::Json<Vec<String>>,
    pub indexed_at: Option<Timestamp>,
}
