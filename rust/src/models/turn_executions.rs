//! `turn_executions` — one MessageProcessor turn's lifecycle row
//! (`2026_12_02_000300_create_conversation_tables.rs:226`).
//! v1: `backend/models/turn_execution.py` (170 lines, 0 raw-SQL statements).
//!
//! `state` HAS A CLOSED-SET CHECK, so it is an `Enum`: `working`, `completed`,
//! `cancelled`, `crashed` — one non-terminal and three terminal (`turn_execution.py:40-44`).
//!
//! `type` AND `stop_reason` ARE FREE TEXT, and `type` IS A KEYWORD
//! ---------------------------------------------------------------
//! `type TEXT` has no `CHECK`, so it stays a `String`; v1 calls it a real column and not a
//! transient envelope field (`turn_execution.py:28-30`), and the DDL keeps it for exactly
//! that reason. As a Rust keyword it is written `r#type`, which the macro's column-name
//! derivation unraws back to `type`. `stop_reason` is likewise an open set.
//!
//! `started_at` IS NOT A MANAGED STAMP. The table has no `created_at`/`updated_at` at all,
//! so the framework touches nothing: `#[default]` is what lets a create leave
//! `DEFAULT (datetime('now'))` to fire, and v1's own inserts rely on the same default.
//! `ended_at` NULL is the lifecycle's live-row marker — v1's `open_turn` scope filters
//! `ended_at IS NULL` (`turn_execution.py:62-70`) — so it is a state, not an absence.
//! `input_id` carries no foreign key by design (DDL comment).

use laravel::Enum;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// The four states `turn_executions.state`'s CHECK permits, in v1's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TurnExecutionState {
    Working,
    Completed,
    Cancelled,
    Crashed,
}

#[model(table = "turn_executions")]
pub struct TurnExecution {
    pub id: i64,
    pub channel: String,
    pub r#type: Option<String>,
    pub turn_id: i64,
    #[default]
    pub started_at: Timestamp,
    /// NULL while the turn is still open.
    pub ended_at: Option<Timestamp>,
    #[default]
    pub cancel_requested: bool,
    #[default]
    pub state: TurnExecutionState,
    pub stop_reason: Option<String>,
    pub input_id: Option<i64>,
}
