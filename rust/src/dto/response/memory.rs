//! v1: `backend/api/response/memory.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct MemoryHitResponse {
    #[serde(rename = "type")]
    pub type_: String,
    pub content: String,
    pub score: f64,
    pub confidence: Option<f64>,
    pub created_at: Option<String>,
}
