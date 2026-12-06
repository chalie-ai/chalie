//! v1: `backend/api/dto/network.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct NetworkState {
    pub deployment_domain: String,
    pub ssl_enabled: bool,
    pub ssl_cert_present: bool,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct NetworkUpdate {
    // v1 Field('^[A-Za-z0-9.\\-:]*$')) has no framework rule equivalent.
    // v1 Field(pattern='^[A-Za-z0-9.\\-:]*$')) is not expressible as a framework rule.
    #[validate(max_length(253))]
    pub deployment_domain: String,
    pub ssl_enabled: bool,
    // v1 `File` (api/dto/boundary.py): multipart upload field, not a JSON value.
    pub ssl_cert: Option<String>,
    // v1 `File` (api/dto/boundary.py): multipart upload field, not a JSON value.
    pub ssl_key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkUpdateResult {
    pub ssl_enabled: bool,
    pub restarting: bool,
}
