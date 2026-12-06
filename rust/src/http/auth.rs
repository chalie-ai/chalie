//! `/api/auth/*` — v1 `backend/api/user_auth.py`, 4 routes on the
//! `user_auth` namespace (`path='/api/auth'`).
//!
//! Three of them are the gate's own surface and therefore public: `status`,
//! `register`, `login`. `logout` carries `@require_auth`. v1's codes are exact:
//! register `201`/`409`/`422`, login `200`/`401`/`422`/`429` (`429` is the
//! attempt throttle), logout `200`.

use crate::dto::contract::auth::{AuthStatus, LoginRequest, RegisterRequest, VaultResult};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/auth/status` — v1 `AuthStatusResource.get`, `AuthStatus`.
/// Public: the frontend calls it before anyone is signed in.
pub async fn status() -> NotBuilt<AuthStatus> {
    NotBuilt::new("GET /api/auth/status")
}

/// `POST /api/auth/register` — v1 `RegisterResource.post`, body
/// `RegisterRequest`, `VaultResult`. `409 "Master account already exists"` —
/// decision 19's single account (`rust/plan/identity.md`).
pub async fn register(Valid(_body): Valid<RegisterRequest>) -> NotBuilt<VaultResult> {
    NotBuilt::new("POST /api/auth/register")
}

/// `POST /api/auth/login` — v1 `LoginResource.post`, body `LoginRequest`,
/// `VaultResult`. `401` bad credentials, `429` throttled.
///
/// v1's password IS the vault key (`identity.md`), so this is the one route where
/// Laravel's `Auth::attempt` cannot stand in for the handler: it has to open the
/// vault before it can answer.
pub async fn login(Valid(_body): Valid<LoginRequest>) -> NotBuilt<VaultResult> {
    NotBuilt::new("POST /api/auth/login")
}

/// `POST /api/auth/logout` — v1 `LogoutResource.post`, `VaultResult`. Gated.
pub async fn logout() -> NotBuilt<VaultResult> {
    NotBuilt::new("POST /api/auth/logout")
}
