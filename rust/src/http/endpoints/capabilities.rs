use crate::dto::query::listing::Listing;
use crate::dto::response::capabilities::{CapabilityDetailResponse, CapabilitySummaryResponse};
use laravel::pagination::Paginator;
use laravel::prelude::*;

/// Both routes enumerate v1's live capability registry — `_load_caps()`
/// (`backend/api/endpoints/capabilities.py:55-63`, a lazy
/// `from capabilities import load_capabilities`). The summary and detail bodies are
/// built from the adapter objects (`title`, `unavailable_reason()`, `is_connected()`,
/// `setup_code()`, …); the only table-backed field in either body is
/// `_get_last_sync_at(cap_id)` (`:65+`). No capability registry exists in this crate,
/// so a listing here would have nothing to enumerate — an empty `Paginator` would be
/// a lie, not a page.
pub async fn all(
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<CapabilitySummaryResponse>>> {
    laravel::abort!(501, "GET /api/capabilities/all is not implemented");
}

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<CapabilityDetailResponse>> {
    // Same registry: the id is a capability KEY (`capabilities/<id>.py` adapter), not a
    // row id, so the 404 (`f"Capability not found: {cap_id}"`) has no table to miss.
    laravel::abort!(501, "GET /api/capabilities/{{id}} is not implemented");
}
