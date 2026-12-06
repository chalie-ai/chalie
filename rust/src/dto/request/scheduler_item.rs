//! v1: `backend/api/request/scheduler_item.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct SchedulerItemRequest {
    #[validate(min_length(1), max_length(1000))]
    pub message: String,
    pub start_at: Option<String>,
    pub minute: String,
    pub hour: String,
    pub day: String,
    pub month: String,
    pub weekday: String,
    pub enabled: bool,
    pub channel: String,
}
