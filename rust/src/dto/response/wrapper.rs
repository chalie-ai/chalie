//! v1: `backend/api/response/wrapper.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct Wrapper {
    pub id: String,
    pub wrapper_id: String,
    pub name: String,
    pub metadata: Value,
    pub last_seen_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WrapperCreated {
    pub wrapper_id: String,
    pub token: String,
}
