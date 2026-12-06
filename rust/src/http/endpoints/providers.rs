//! `/api/providers` — v1 `Providers` (`endpoints/providers.py`).
//!
//! `id_type = int`; all four handlers are cookie-only.

use crate::dto::query::listing::Listing;
use crate::dto::request::provider::ProviderRequest;
use crate::dto::response::provider::Provider;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/providers/all` — v1 `get_all`, listing of `Provider`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<Provider>> {
    NotBuilt::new("GET /api/providers/all")
}

/// `GET /api/providers/{id}` — v1 `get`, single `Provider`.
pub async fn show(Params(_id): Params<String>) -> NotBuilt<Provider> {
    NotBuilt::new("GET /api/providers/{id}")
}

/// `POST /api/providers/{id}` — v1 `post`, body `ProviderRequest`;
/// `404 "Provider not found"`, `409 "A provider with that name already exists"`.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ProviderRequest>,
) -> NotBuilt<Provider> {
    NotBuilt::new("POST /api/providers/{id}")
}

/// `DELETE /api/providers/{id}` — v1 `delete`; `409 "Provider is in use"`,
/// otherwise an idempotent `204` even when already gone.
pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/providers/{id}")
}
