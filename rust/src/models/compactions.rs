//! `compactions` — one conversation watermark (`2026_12_02_000300_create_conversation_tables.rs:143`).
//! v1: `backend/models/compaction.py` (76 lines, 0 raw-SQL statements).
//!
//! No CHECK on any column, so nothing here is an `Enum`; the MAIN/FORK axis is encoded
//! in `opening_id` being NULL or not, not in a column of its own
//! (`compaction.py:1-18`), which is why both id columns are nullable `i64` with no
//! default. `created_at` is the table's only timestamp and the framework fills it.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "compactions")]
pub struct Compaction {
    pub id: i64,
    pub channel: String,
    pub opening_id: Option<i64>,
    pub compacted_up_to_id: Option<i64>,
    pub content: String,
    pub created_at: Timestamp,
}
