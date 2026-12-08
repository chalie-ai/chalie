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
    #[validate(required, min_length(1))]
    pub username: String,
    #[validate(required, min_length(8))]
    pub password: laravel::hash::Password,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct LoginRequest {
    #[validate(required, min_length(1))]
    pub username: String,
    #[validate(required)]
    pub password: laravel::hash::Password,
}

/// v1 `api/dto/auth.py:41-49` — `ok` is on the wire for all three auth verbs
/// (`user_auth.py:135` register, `:188` login, `:220` logout), and `vault_state`
/// is absent on logout, which the skip on the `Option` reproduces.
#[derive(Debug, Clone, Serialize)]
pub struct VaultResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_state: Option<String>,
}
