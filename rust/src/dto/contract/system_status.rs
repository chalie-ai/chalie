//! v1: `backend/api/dto/system_status.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct SystemStatus {
    pub status: String,
    pub memory: Value,
    pub storage: Value,
    pub memory_store_error: Option<String>,
    pub database_error: Option<String>,
}
