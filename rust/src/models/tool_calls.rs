//! `tool_calls` — one ability invocation (`2026_12_02_000300_create_conversation_tables.rs:106`).
//! v1: `backend/models/tool_call.py` (232 lines, 4 raw-SQL statements).
//!
//! `state` HAS A CLOSED-SET CHECK, so it is an `Enum`: `started`, `done`, `error`
//! (`tool_call.py:47-49`, and the DDL comment insists the lifecycle is STORED, never
//! re-derived by parsing the result). `tool_name` has no CHECK — it names a registered
//! ability, an open set — so it stays a `String`.
//!
//! `params` IS JSON; `result` AND `summary` ARE NOT
//! ------------------------------------------------
//! `params TEXT DEFAULT '{}'`, written `json.dumps(params)` and read back with
//! `json.loads` (`tool_call.py:90`, `abilities/_read_guard.py:146`), so it is `db::Json`.
//! Its column is nullable, hence `Option`. `result TEXT DEFAULT ''` is the tool's own
//! text — v1 writes `result=""` when a call opens (`services/tool_call_service.py:77`) —
//! and `summary TEXT DEFAULT ''` is the one-line `act_summary`. Both are
//! nullable-but-defaulted-to-`''`: `db::Json` would turn every row v1 wrote into a QUERY
//! error, so both stay `Option<String>` (Dylan's rule 4, and the case
//! `super::memory_map` documents for `cues`).
//!
//! `transcript_id` is a plain `i64`: the DDL declares `FOREIGN KEY (transcript_id)
//! REFERENCES transcript(id)`, so it is the one table in this tranche whose relation the
//! schema states, and no `#[belongs_to]` is declared here — relations land with the pass
//! that traverses them. There is deliberately no `turn` column: a turn's calls are derived
//! by joining `transcript` on `(channel, turn_id)` (`tool_call.py:100-124`).
//!
//! `ended_at` is NULL while the call is open — a state, not a missing timestamp.

use laravel::Enum;
use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// The three states `tool_calls.state`'s CHECK permits, in v1's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallState {
    Started,
    Done,
    Error,
}

#[model(table = "tool_calls")]
pub struct ToolCall {
    pub id: i64,
    pub transcript_id: i64,
    pub tool_name: String,
    /// JSON object in a TEXT column, default `'{}'`.
    #[default]
    pub params: Option<db::Json<serde_json::Value>>,
    /// The tool's own text. `DEFAULT ''`, so not `db::Json` — see the header.
    #[default]
    pub result: Option<String>,
    /// The ability's one-line `act_summary`. `DEFAULT ''`, so not `db::Json`.
    #[default]
    pub summary: Option<String>,
    pub created_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    #[default]
    pub state: ToolCallState,
}
