use crate::dto::query::listing::Listing;
use crate::dto::response::capabilities::{CapabilityDetailResponse, CapabilitySummaryResponse};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<CapabilitySummaryResponse>> {
    NotBuilt::new("GET /api/capabilities/all")
}

pub async fn show(Params(_id): Params<String>) -> NotBuilt<CapabilityDetailResponse> {
    NotBuilt::new("GET /api/capabilities/{id}")
}
