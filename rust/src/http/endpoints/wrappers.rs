use crate::dto::query::listing::Listing;
use crate::dto::request::wrapper::WrapperCreate;
use crate::dto::response::wrapper::{Wrapper, WrapperCreated};
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<Wrapper>>> {
    laravel::abort!(501, "GET /api/wrappers/all is not implemented");
}

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<Wrapper>> {
    laravel::abort!(501, "GET /api/wrappers/{{id}} is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<WrapperCreate>,
) -> laravel::Result<Json<WrapperCreated>> {
    laravel::abort!(501, "POST /api/wrappers/{{id}} is not implemented");
}

pub async fn destroy(Params(_id): Params<String>) -> laravel::Result<Json<Wrapper>> {
    laravel::abort!(501, "DELETE /api/wrappers/{{id}} is not implemented");
}
