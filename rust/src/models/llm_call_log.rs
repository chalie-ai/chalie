//! `llm_call_log` — one call's token and latency telemetry
//! (`2026_12_02_000500_create_product_tables.rs:92`).
//! v1: `backend/models/llm_call_log.py` (37 lines, 0 raw-SQL statements — pure CRUD;
//! the reporting SQL lives in `services/llm_log_service.py`).
//!
//! NO AUTOINCREMENT ON THE KEY, AND WHY THAT IS NOT A PROBLEM HERE
//! ---------------------------------------------------------------
//! `id INTEGER PRIMARY KEY` — the one key in this tranche without `AUTOINCREMENT`. An
//! integer key is still `KeySource::Database`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:307`), so a create that omits it takes
//! `insert_get_id` and SQLite assigns `max(rowid)+1`
//! (`laravel-rust-database-0.2.0/src/model/create.rs:859`). Nothing needs to supply it.
//! What the missing `AUTOINCREMENT` actually costs is id stability: a deleted newest row
//! frees its id for reuse, unlike every other table here. It carries no foreign key and
//! nothing references it, so the reuse is harmless — and this is the reason it is worth
//! noting rather than quietly matching v2's other tables.
//!
//! `type` is `TEXT NOT NULL DEFAULT 'background'` with no `CHECK` — the usage labels come
//! from the calling config, an open set — so it stays a `String`, and as a Rust keyword it
//! is written `r#type` while the column stays `type`. `prefill_ms` and `decode_ms` are
//! NULL when the provider reported no timing split and are explicitly never 0-coerced
//! (DDL comment), so they are `Option<f64>`, not `f64`.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "llm_call_log")]
pub struct LlmCallLog {
    /// `INTEGER PRIMARY KEY`, no AUTOINCREMENT: the database still assigns it.
    pub id: i64,
    #[default]
    pub r#type: String,
    pub provider: String,
    pub model: String,
    pub channel: Option<String>,
    #[default]
    pub tokens_input: i64,
    #[default]
    pub tokens_output: i64,
    #[default]
    pub tokens_cache_read: i64,
    #[default]
    pub tokens_cache_create: i64,
    #[default]
    pub tokens_thinking: i64,
    #[default]
    pub latency_ms: i64,
    pub prefill_ms: Option<f64>,
    pub decode_ms: Option<f64>,
    pub created_at: Timestamp,
}
