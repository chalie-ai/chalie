//! v1: `backend/api/response/provider.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Provider {
    pub id: i64,
    pub name: String,
    pub platform: String,
    pub model: String,
    pub host: Option<String>,
    pub dimensions: Option<i64>,
    pub timeout: Option<i64>,
    pub supports_vision: bool,
    pub context_window: Option<i64>,
}
