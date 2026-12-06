//! v1: `backend/api/response/scheduler_item.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SchedulerItem {
    pub id: i64,
    pub message: String,
    pub start_at: Option<String>,
    pub minute: String,
    pub hour: String,
    pub day: String,
    pub month: String,
    pub weekday: String,
    pub enabled: i64,
    pub channel: Option<String>,
    pub created_by_session: Option<String>,
    pub created_at: String,
}
