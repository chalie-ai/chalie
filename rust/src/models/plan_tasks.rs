//! `plan_tasks` — one step of a turn's plan (`2026_12_02_000300_create_conversation_tables.rs:184`).
//! v1: `backend/models/plan_task.py` (62 lines, 1 raw-SQL statement).
//!
//! `status` HAS A CLOSED-SET CHECK, so it is an `Enum`: `todo`, `in_progress`, `done`,
//! `cancelled` — v1's four `ClassVar` labels (`plan_task.py:24-27`). Snake-case serde
//! names store exactly the four strings the CHECK lists, and `#[default]` covers
//! `DEFAULT 'todo'`.
//!
//! `UNIQUE (transcript_id, position)` is the row's business key: one task per slot in one
//! turn. `#[model]` takes a single key column
//! (`laravel-rust-model-macros-0.2.0/src/model.rs:1482` refuses a second `#[key]`), so the
//! surrogate `id INTEGER PRIMARY KEY AUTOINCREMENT` is the model key and the pair stays a
//! DDL constraint — the same resolution `super::transcript_file` and
//! `super::data_graph_edges` record.
//!
//! No timestamp columns at all: `transcript_id` is the only `REFERENCES` clause.

use laravel::Enum;
use laravel::model::model;
use serde::{Deserialize, Serialize};

/// The four statuses `plan_tasks.status`'s CHECK permits, in v1's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PlanTaskStatus {
    Todo,
    InProgress,
    Done,
    Cancelled,
}

#[model(table = "plan_tasks")]
pub struct PlanTask {
    pub id: i64,
    pub transcript_id: i64,
    pub position: i64,
    pub title: String,
    pub task: String,
    #[default]
    pub status: PlanTaskStatus,
}
