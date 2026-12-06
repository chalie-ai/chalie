use crate::dto::contract::auth::{AuthStatus, LoginRequest, RegisterRequest, VaultResult};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn status() -> NotBuilt<AuthStatus> {
    NotBuilt::new("GET /api/auth/status")
}

pub async fn register(Valid(_body): Valid<RegisterRequest>) -> NotBuilt<VaultResult> {
    NotBuilt::new("POST /api/auth/register")
}

pub async fn login(Valid(_body): Valid<LoginRequest>) -> NotBuilt<VaultResult> {
    NotBuilt::new("POST /api/auth/login")
}

pub async fn logout() -> NotBuilt<VaultResult> {
    NotBuilt::new("POST /api/auth/logout")
}
