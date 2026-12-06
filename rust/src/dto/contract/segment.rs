//! v1: `backend/api/dto/segment.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    #[serde(rename = "type")]
    pub type_: String,
    pub content: Option<String>,
    pub tag: Option<String>,
    pub synthesis: Option<String>,
    pub payload: Option<Value>,
    pub created_at: Option<String>,
}
