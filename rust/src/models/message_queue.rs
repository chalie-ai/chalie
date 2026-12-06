//! `message_queue` — a message waiting while its lane is busy
//! (`2026_12_02_000300_create_conversation_tables.rs:249`).
//! v1: `backend/models/message_queue.py` (86 lines, 0 raw-SQL statements).
//!
//! NO TIMESTAMP COLUMNS AT ALL, so `time` is just a column
//! -------------------------------------------------------
//! The DDL has no `created_at`/`updated_at` — `time TEXT NOT NULL DEFAULT
//! (datetime('now'))` is its arrival instant — so the framework stamps nothing here and
//! `#[default]` on `time` is what lets a create leave the SQL default to fire. That is the
//! same shape as `tool_configs`' non-managed stamps, not `transcript`'s.
//!
//! `files` AND `origin` ARE JSON; `hidden` IS A BOOLEAN
//! ----------------------------------------------------
//! `files TEXT` is NULL or `json.dumps` of a list of documents-relative paths
//! (`services/message_queue_service.py:73,85`), so it is `Option<db::Json<Vec<String>>>`:
//! nullable, and never the empty string. `origin TEXT` is NULL or `json.dumps` of the
//! sender's origin object (`:77`), whose shape is not fixed by anything in v1, so its
//! value type is `serde_json::Value` rather than an invented struct.
//!
//! `role` and `channel` have no `CHECK`, so both stay `String`: v1 documents four role
//! values (`message_queue.py:12-15`) but the column accepts any of them plus more.
//! `thread_id NOT NULL DEFAULT 0` — 0 is the main lane, a real value, not a missing one.

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "message_queue")]
pub struct MessageQueue {
    pub id: i64,
    pub channel: String,
    pub role: String,
    #[default]
    pub thread_id: i64,
    pub message: String,
    /// JSON array of paths in a TEXT column; NULL when the message carries none.
    pub files: Option<db::Json<Vec<String>>>,
    pub tool_call_id: Option<i64>,
    /// JSON of the sender's origin in a TEXT column; NULL when there is none.
    pub origin: Option<db::Json<serde_json::Value>>,
    pub response_id: Option<i64>,
    #[default]
    pub hidden: bool,
    #[default]
    pub time: Timestamp,
}
