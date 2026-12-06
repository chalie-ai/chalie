//! The auth gate, as route middleware. v1: `backend/api/auth.py`.
//!
//! v1 applies `@require_auth` / `@require_session` to every generated handler
//! individually — 408 decorated methods across 63 files. Here it is one group
//! attribute on the `/api` prefix (`src/routes.rs`), which is the framework's
//! own `Authenticate` middleware, so the session guard decides who is in.
//!
//! Two registrations outside this lane are needed before `Authenticate` can
//! resolve a user; both are reported, neither is invented here:
//!
//!   1. `src/models/users.rs` — `#[derive(Authenticatable)]` plus
//!      `#[auth(username)]` on `username` (the file's own comment says so).
//!   2. `src/app.rs` — `.with_auth(|auth, _| auth.session::<model::Users<User>>())`.
//!
//! Until 1 and 2 land, a gated route has no guard to resolve and every request
//! to it fails rather than 401ing. `laravel::auth::Authenticate` is kept as the
//! mount anyway: it is the framework surface the identity plan says to use, and
//! an unmoved decorator port is what `rust/plan/identity.md` rules out.
//!
//! v1 rules the guard alone does not carry, for a later tranche:
//!
//!   * sealed vault refuses BOTH paths (`validate_session` checks it for the
//!     cookie; the bearer branch checks `get_vault_service().is_unlocked()`).
//!   * a valid bearer token sets `g.wrapper_id`; a cookie session leaves it null.
//!     `cookie_only_methods` then turns a wrapper caller into an enveloped
//!     `403 "This action requires cookie session auth"` — 27 controllers declare
//!     it, listed per controller in `src/routes.rs`.
//!   * the 401 body is `{"error": "Authentication required"}`, not the
//!     `{success, result}` envelope (`envelope::unauthenticated`), so the
//!     framework's `{"message": ...}` needs a renderer in `app.rs` to match.

use laravel::auth::Authenticate;
use laravel::http::MiddlewareGroup;

/// The `/api` group's gate: a logged-in principal or nothing.
pub fn gated() -> MiddlewareGroup {
    MiddlewareGroup::new().with(Authenticate)
}
