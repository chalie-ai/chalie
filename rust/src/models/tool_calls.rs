use laravel::Enum;
use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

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
    #[default]
    pub params: Option<db::Json<serde_json::Value>>,
    #[default]
    pub result: Option<String>,
    #[default]
    pub summary: Option<String>,
    pub created_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    #[default]
    pub state: ToolCallState,
}
