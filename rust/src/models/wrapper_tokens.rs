use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "wrapper_tokens")]
pub struct WrapperToken {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub wrapper_id: String,
    #[default]
    pub metadata: db::Json<BTreeMap<String, serde_json::Value>>,
    pub last_seen_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
}
