use crate::dto::query::listing::Listing;
use crate::dto::request::lists::ListRequest;
use crate::dto::response::lists::ListResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<ListResponse>> {
    NotBuilt::new("GET /api/lists/all")
}

pub async fn show(Params(_id): Params<String>) -> NotBuilt<ListResponse> {
    NotBuilt::new("GET /api/lists/{id}")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ListRequest>,
) -> NotBuilt<ListResponse> {
    NotBuilt::new("POST /api/lists/{id}")
}

pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<ListResponse> {
    NotBuilt::new("DELETE /api/lists/{id}")
}
