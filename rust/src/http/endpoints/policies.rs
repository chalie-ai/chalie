use crate::dto::query::listing::Listing;
use crate::dto::request::policies::PolicyUpsertRequest;
use crate::dto::response::policies::PolicyResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<PolicyResponse>> {
    NotBuilt::new("GET /api/policies/all")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<PolicyUpsertRequest>,
) -> NotBuilt<PolicyResponse> {
    NotBuilt::new("POST /api/policies/{id}")
}
