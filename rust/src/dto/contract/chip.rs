//! v1: `backend/api/dto/chip.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct DelegateRef {
    pub channel: String,
    pub turn_id: i64,
    pub working: bool,
    pub crashed: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chip {
    pub id: i64,
    pub tool_name: String,
    pub params: Value,
    pub summary: String,
    pub state: String,
    pub ended_at: Option<String>,
    pub delegate: Option<DelegateRef>,
}
