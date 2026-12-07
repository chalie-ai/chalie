use crate::dto::query::listing::Listing;
use crate::dto::request::policies::PolicyUpsertRequest;
use crate::dto::response::policies::PolicyResponse;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<PolicyResponse>>> {
    laravel::abort!(501, "GET /api/policies/all is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<PolicyUpsertRequest>,
) -> laravel::Result<Json<PolicyResponse>> {
    laravel::abort!(501, "POST /api/policies/{{id}} is not implemented");
}
