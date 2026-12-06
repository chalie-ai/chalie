//! v1: `backend/api/dto/error.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct Error {
    pub error: String,
    pub details: Option<Vec<Value>>,
}
