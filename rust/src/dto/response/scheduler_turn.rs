//! v1: `backend/api/response/scheduler_turn.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SchedulerTurn {
    pub turn_id: i64,
    pub gist: Option<String>,
    pub preview: String,
    pub minute: String,
    pub hour: String,
    pub day: String,
    pub month: String,
    pub weekday: String,
}
