//! v1: `backend/api/response/capabilities.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct CapabilitySummaryResponse {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub available: bool,
    pub unavailable_reason: Option<String>,
    pub connected: bool,
    pub status_note: Option<String>,
    pub setup_code: Option<String>,
    pub last_sync_at: Option<String>,
    pub providers: Vec<String>,
    pub fields: Option<Vec<Value>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CapabilityDetailResponse {
    pub id: String,
    pub name: String,
    pub version: String,
    pub connected: bool,
    pub last_sync_at: Option<String>,
    pub config: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct CapabilityStatusResponse {
    pub id: String,
    pub available: bool,
    pub unavailable_reason: Option<String>,
    pub connected: bool,
    pub pending: bool,
    pub status_note: Option<String>,
    pub setup_code: Option<String>,
    pub last_sync_at: Option<String>,
}
