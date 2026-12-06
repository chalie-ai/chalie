//! v1: `backend/api/response/provider_credential.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ProviderCredential {
    pub id: i64,
    pub api_key: Option<String>,
}
