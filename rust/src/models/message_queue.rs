use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "message_queue")]
pub struct MessageQueue {
    pub id: i64,
    pub channel: String,
    pub role: String,
    #[default]
    pub thread_id: i64,
    pub message: String,
    pub files: Option<db::Json<Vec<String>>>,
    pub tool_call_id: Option<i64>,
    pub origin: Option<db::Json<serde_json::Value>>,
    pub response_id: Option<i64>,
    #[default]
    pub hidden: bool,
    #[default]
    pub time: Timestamp,
}
