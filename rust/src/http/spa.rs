//! The SPA mounts — v1 `backend/api/__init__.py:176-276` (`_register_static_routes`).
//!
//! Two Vite builds are served verbatim: `apps/interface/dist` (chat SPA at `/`,
//! plus the `login/` and `on-boarding/` multi-page entries) and
//! `apps/brain/dist` (admin SPA at `/brain/`, session-gated). v1 registers 9 GET
//! rules for them; all 9 are here.
//!
//! `index.html` documents are `no-cache`, files under `assets/` are
//! `public, max-age=31536000, immutable` because Vite content-hashes their names
//! (`__init__.py:193-213`). Those headers are the handler's job, not the mount's.
//!
//! UNPORTABLE AS WRITTEN: `/brain/` and `/brain/<path>` gate on
//! `validate_session(request)` and REDIRECT to `/login/?next=…` on failure — an
//! HTML redirect from an API-shaped gate. Under the framework that is
//! `laravel::auth::Authenticate` plus `#[laravel::auth::page(login)]`, which
//! answers 401 to a JSON client and redirects a browser. The redirect target and
//! the `next` round-trip are a tranche-2 decision, so the mount is real and the
//! body is a stub.

use crate::http::envelope::{Envelope, NotBuilt};
use laravel::prelude::*;
use serde_json::json;

/// `GET /brain/` — the admin SPA index, session-gated in v1.
pub async fn brain_index() -> NotBuilt<()> {
    NotBuilt::new("GET /brain/")
}

/// `GET /brain/{*path}` — v1 `brain_static`, session-gated; a miss falls back to
/// the brain index document rather than 404ing.
pub async fn brain_static(Params(_path): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("GET /brain/{*path}")
}

/// `GET /login/` — the interface `login/index.html` entry. Pre-auth.
pub async fn login_index() -> NotBuilt<()> {
    NotBuilt::new("GET /login/")
}

/// `GET /on-boarding/` — the interface `on-boarding/index.html` entry. Pre-auth.
pub async fn onboarding_index() -> NotBuilt<()> {
    NotBuilt::new("GET /on-boarding/")
}

/// `GET /` — the interface chat SPA index.
pub async fn interface_index() -> NotBuilt<()> {
    NotBuilt::new("GET /")
}

/// `GET /{*path}` — v1 `interface_static`, the catch-all that must be registered
/// last.
///
/// The `/api` guard is the one piece of v1 behaviour implemented here rather than
/// stubbed, because stubbing it would change what a typo costs: v1 answers an
/// unregistered API path with an enveloped JSON 404 so it cannot be mistaken for
/// a success, and serving the SPA index instead is the bug its comment names
/// (`__init__.py:260-264`).
pub async fn interface_static(Params(path): Params<String>) -> Response {
    if path == "api" || path.starts_with("api/") {
        return (
            StatusCode::NOT_FOUND,
            Json(Envelope::failure("Not found", None)),
        )
            .into_response();
    }

    NotBuilt::<()>::new("GET /{*path}").into_response()
}

/// Kept so the tranche that serves real files uses v1's exact cache strings.
pub const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
/// v1's `index.html` cache header.
pub const CACHE_NO_STORE: &str = "no-cache, no-store, must-revalidate";

/// Unused today: v1's `_send_index` shape for a document that is not the index.
pub fn not_found_body() -> serde_json::Value {
    json!({ "success": false, "result": [], "error": "Not found" })
}
