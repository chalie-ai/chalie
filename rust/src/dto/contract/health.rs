//! v1: `backend/api/dto/health.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub status: String,
    pub version: String,
}

// v1 model_config: extra="allow" (open body).
#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ClientTelemetry {}
