use laravel::Enum;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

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
    pub ended_at: Option<Timestamp>,
    #[default]
    pub cancel_requested: bool,
    #[default]
    pub state: TurnExecutionState,
    pub stop_reason: Option<String>,
    pub input_id: Option<i64>,
}
