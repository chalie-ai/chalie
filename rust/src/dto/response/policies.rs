//! v1: `backend/api/response/policies.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PolicyResponse {
    pub channel: String,
    pub permission: String,
    pub setting: String,
    pub label: String,
    pub group: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlockedEntryResponse {
    pub action_id: String,
    pub context: String,
    pub reason: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PermissionOriginResponse {
    #[serde(rename = "type")]
    pub type_: String,
    pub turn_id: i64,
}
