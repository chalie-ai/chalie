use crate::dto::query::listing::Listing;
use crate::dto::response::capabilities::{CapabilityDetailResponse, CapabilitySummaryResponse};
use laravel::prelude::*;

pub async fn all(
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Vec<CapabilitySummaryResponse>>> {
    laravel::abort!(501, "GET /api/capabilities/all is not implemented");
}

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<CapabilityDetailResponse>> {
    laravel::abort!(501, "GET /api/capabilities/{{id}} is not implemented");
}
