//! v1: `backend/api/dto/observability_records.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct RecordsPage {
    pub generated_at: String,
    pub source: String,
    pub rows: Vec<Value>,
    pub offset: i64,
    pub limit: i64,
    pub returned: i64,
    pub has_more: bool,
}
