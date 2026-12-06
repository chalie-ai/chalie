//! `transcript` — the conversation log (`backend/schema.sql:431`).
//!
//! Singular table name, so `table = "transcript"` is load-bearing: the framework's
//! inference would pluralise `Transcript` to `transcripts` and every query would fail
//! with `no such table` at run time.
//!
//! `turn_id` and `thread_id` are nullable with no default by design — v1 leaves them
//! NULL only on rows copied forward from a release that predates turns — so they are
//! `Option<i64>`, not `i64`. `created_at` is the one timestamp column named
//! `created_at` on this table, and there is no `updated_at`: the framework therefore
//! sets `created_at` on create and never touches an `updated_at` that does not exist.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "transcript")]
pub struct Transcript {
    pub id: i64,
    pub channel: String,
    pub role: String,
    pub content: String,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    #[default]
    pub internal: Option<bool>,
    pub deliberation_score: Option<f64>,
    pub created_at: Timestamp,
    #[default]
    pub xml_migrated: bool,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub location_name: Option<String>,
    pub turn_id: Option<i64>,
    #[default]
    pub settled: bool,
    #[default]
    pub joined: bool,
    pub thread_id: Option<i64>,
}
