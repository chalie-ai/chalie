//! v1: `backend/api/dto/observability_errors.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct LogError {
    pub timestamp: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorsList {
    pub generated_at: String,
    pub errors: Vec<LogError>,
}
