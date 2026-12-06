//! v1: `backend/api/dto/auth.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AuthStatus {
    pub has_master_account: bool,
    pub has_providers: bool,
    pub has_session: bool,
    pub vault_state: String,
    pub has_vision_provider: bool,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct RegisterRequest {
    #[validate(min_length(1))]
    pub username: String,
    #[validate(min_length(8))]
    pub password: String,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct LoginRequest {
    #[validate(min_length(1))]
    pub username: String,
    #[validate(min_length(1))]
    pub password: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultResult {
    pub ok: bool,
    pub vault_state: String,
}
