use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "user_synthesis")]
pub struct UserSynthesis {
    pub id: i64,
    pub version: i64,
    pub content: String,
    pub created_at: Timestamp,
}
