use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "scheduled_items")]
pub struct ScheduledItem {
    pub id: i64,
    pub message: String,
    pub start_at: Timestamp,
    #[default]
    pub cron_minute: String,
    #[default]
    pub cron_hour: String,
    #[default]
    pub cron_dom: String,
    #[default]
    pub cron_month: String,
    #[default]
    pub cron_dow: String,
    #[default]
    pub enabled: bool,
    pub channel: Option<String>,
    pub created_by_session: Option<String>,
    pub created_at: Timestamp,
}
