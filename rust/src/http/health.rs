//! `/health`, `/ready`, `/metrics` — v1 `health_ns` (`system.py:48`,
//! `path="/"`), i.e. OUTSIDE `/api`. Mounted by `src/routes.rs` without the
//! `/api` prefix for exactly that reason.
//!
//! The framework has a health route of its own — `routing.health("/up")` — but it
//! answers a bare 200/503 and checks nothing, while v1 answers typed DTOs
//! (`Health`, `Readiness`) that the frontend and the desktop app already read. It
//! is not mounted here: it would be a new endpoint, and `/up` is not v1's path.

use crate::dto::contract::health::{ClientTelemetry, Health};
use crate::dto::contract::readiness::Readiness;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /health` — v1 `HealthResource.get`, `Health`. Unauthenticated: it is the
/// liveness probe.
pub async fn health() -> NotBuilt<Health> {
    NotBuilt::new("GET /health")
}

/// `POST /health` — v1 `HealthResource.post`, body `ClientTelemetry`, `Health`.
/// Gated (`@require_auth`) even though the GET is not.
pub async fn health_post(Valid(_body): Valid<ClientTelemetry>) -> NotBuilt<Health> {
    NotBuilt::new("POST /health")
}

/// `GET /ready` — v1 `ReadinessResource.get`, `Readiness`. Unauthenticated; v1
/// answers `503` with the same body when not ready.
pub async fn ready() -> NotBuilt<Readiness> {
    NotBuilt::new("GET /ready")
}

/// `GET /metrics` — v1 `MetricsResource.get`. Gated (`@require_session`).
///
/// Not an envelope response: v1 declares `@responds(code=200)` with no DTO —
/// "opaque service-owned body" — and hands through whatever the metrics service
/// produces.
pub async fn metrics(Query(_query): Query<crate::dto::query::listing::Listing>) -> NotBuilt<()> {
    NotBuilt::new("GET /metrics")
}
