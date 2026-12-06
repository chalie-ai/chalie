use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "policy_blocked_log")]
pub struct PolicyBlockedLog {
    pub id: i64,
    pub action_id: String,
    pub context: String,
    pub reason: String,
    pub params_json: Option<String>,
    pub created_at: Timestamp,
}
