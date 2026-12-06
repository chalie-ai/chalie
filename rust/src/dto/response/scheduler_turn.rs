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
