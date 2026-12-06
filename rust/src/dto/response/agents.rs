//! v1: `backend/api/response/agents.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AgentResponse {
    pub agent_id: i64,
    pub spawned_by_channel: String,
    pub spawned_in_turn: i64,
    #[serde(rename = "type")]
    pub type_: String,
    pub prompt: String,
    pub status: String,
    pub response_id: Option<i64>,
    pub turn_id: i64,
    pub context_id: Option<i64>,
    pub channel: String,
    pub summary: String,
}
