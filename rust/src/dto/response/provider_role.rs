//! v1: `backend/api/response/provider_role.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ProviderRole {
    pub provider: Option<crate::dto::response::provider::Provider>,
    pub source: String,
}
