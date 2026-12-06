//! v1: `backend/api/dto/readiness.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

// v1 model_config: extra="allow" (open body).
#[derive(Debug, Clone, Serialize)]
pub struct Readiness {
    pub ready: bool,
}
