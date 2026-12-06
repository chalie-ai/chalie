use laravel::Enum;
use laravel::model::model;
use serde::{Deserialize, Serialize};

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
