use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "compactions")]
pub struct Compaction {
    pub id: i64,
    pub channel: String,
    pub opening_id: Option<i64>,
    pub compacted_up_to_id: Option<i64>,
    pub content: String,
    pub created_at: Timestamp,
}
