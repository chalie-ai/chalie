//! v1: `backend/api/response/provider_models.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListModelsResult {
    pub models: Vec<ModelInfo>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderTestResult {
    pub success: bool,
    pub model: Option<String>,
    pub latency_ms: Option<i64>,
    pub message: Option<String>,
    pub error: Option<String>,
    pub hint: Option<String>,
}
