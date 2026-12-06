//! `/api/capabilities` — v1 `CapabilitiesEndpoint` (`endpoints/capabilities.py`).

use crate::dto::query::listing::Listing;
use crate::dto::response::capabilities::{CapabilityDetailResponse, CapabilitySummaryResponse};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/capabilities/all` — v1 `get_all`, listing of `CapabilitySummaryResponse`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<CapabilitySummaryResponse>> {
    NotBuilt::new("GET /api/capabilities/all")
}

/// `GET /api/capabilities/{id}` — v1 `get`, single `CapabilityDetailResponse`.
/// `id` is a string (`id_type = str`, the base default).
pub async fn show(Params(_id): Params<String>) -> NotBuilt<CapabilityDetailResponse> {
    NotBuilt::new("GET /api/capabilities/{id}")
}
