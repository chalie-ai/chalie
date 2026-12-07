use crate::dto::query::listing::Listing;
use crate::dto::request::lists::ListRequest;
use crate::dto::response::lists::ListResponse;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<ListResponse>>> {
    laravel::abort!(501, "GET /api/lists/all is not implemented");
}

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<ListResponse>> {
    laravel::abort!(501, "GET /api/lists/{{id}} is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ListRequest>,
) -> laravel::Result<Json<ListResponse>> {
    laravel::abort!(501, "POST /api/lists/{{id}} is not implemented");
}

pub async fn destroy(Params(_id): Params<String>) -> laravel::Result<Json<ListResponse>> {
    laravel::abort!(501, "DELETE /api/lists/{{id}} is not implemented");
}
