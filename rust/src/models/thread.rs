//! `threads` — one thread per exchange (`backend/schema.sql:401`).
//!
//! The struct is `Thread`, the table is `threads`; the explicit `table =` is what
//! keeps that pair from depending on an inflection rule (`Thread` → `threads` happens
//! to be right, `Transcript` → `transcripts` is not — see `super::mod`).
//!
//! `thinking_level` is `TEXT NOT NULL DEFAULT 'auto'` with no `CHECK` in v1, so it
//! stays a `String`: the values are `auto|medium|high` in the Python service, but the
//! schema does not constrain them and porting an enum the database does not enforce
//! would silently reject rows that v1 accepted. Only `policy.setting` — which does
//! carry a `CHECK` — becomes a Rust enum.

use laravel::model::model;

#[model(table = "threads")]
pub struct Thread {
    pub id: i64,
    pub channel: String,
    pub turn_id: i64,
    pub summary: Option<String>,
    pub provider_id: Option<i64>,
    #[default]
    pub thinking_level: String,
    #[default]
    pub archived: bool,
    pub project_id: Option<i64>,
    pub read_row_id: Option<i64>,
}
