//! `agents` — one spawned subagent (`2026_12_02_000300_create_conversation_tables.rs:197`).
//! v1: `backend/models/agent.py` (147 lines, 1 raw-SQL statement).
//!
//! THE KEY IS `agent_id`, NOT `id`. `#[key]` names it; the framework otherwise insists.
//! It is `INTEGER PRIMARY KEY AUTOINCREMENT`, so `KeySource::Database`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:307`) and a create may omit it.
//!
//! `status` HAS A CLOSED-SET CHECK, so it is an `Enum`: `running`, `waiting`, `done`,
//! `cancelled`, `failed`. v1 kept the same five as `ClassVar` strings
//! (`agent.py:41-45`). `type` has no CHECK — it holds the spawning tool's name, an open
//! set — so it stays a `String`, and being a Rust keyword it is written `r#type` while
//! the column stays `type` (`model-macros/model.rs:1038`).
//!
//! `response_id` and `context_id` are the table's only `REFERENCES` clauses (both to
//! `transcript(id)`, `ON DELETE SET NULL`); they are plain nullable `i64` here, with no
//! relation declared, as in every other file in this module tree.

use laravel::Enum;
use laravel::model::model;
use serde::{Deserialize, Serialize};

/// The five statuses `agents.status`'s CHECK permits, in v1's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Running,
    Waiting,
    Done,
    Cancelled,
    Failed,
}

#[model(table = "agents")]
pub struct Agent {
    /// `agent_id INTEGER PRIMARY KEY AUTOINCREMENT`.
    #[key]
    pub agent_id: i64,
    pub spawned_by_channel: String,
    pub spawned_in_turn: i64,
    pub r#type: String,
    pub prompt: String,
    #[default]
    pub status: AgentStatus,
    pub response_id: Option<i64>,
    pub turn_id: i64,
    pub context_id: Option<i64>,
}
