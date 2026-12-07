use crate::dto::query::listing::Listing;
use crate::dto::request::provider::ProviderRequest;
use crate::dto::response::provider::Provider;
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<Provider>>> {
    laravel::abort!(501, "GET /api/providers/all is not implemented");
}

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<Provider>> {
    laravel::abort!(501, "GET /api/providers/{{id}} is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ProviderRequest>,
) -> laravel::Result<Json<Provider>> {
    laravel::abort!(501, "POST /api/providers/{{id}} is not implemented");
}

pub async fn destroy(Params(_id): Params<String>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "DELETE /api/providers/{{id}} is not implemented");
}
