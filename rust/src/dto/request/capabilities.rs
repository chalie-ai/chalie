//! v1: `backend/api/request/capabilities.py` — pass 1B shape only, no behaviour.

// v1 model_config: extra="allow" (open body).
#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct CapabilitySetupRequest {}
