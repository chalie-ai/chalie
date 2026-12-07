use crate::dto::contract::health::{ClientTelemetry, Health};
use crate::dto::contract::readiness::Readiness;
use laravel::prelude::*;

pub async fn health() -> laravel::Result<Json<Health>> {
    laravel::abort!(501, "GET /health is not implemented");
}

pub async fn health_post(Valid(_body): Valid<ClientTelemetry>) -> laravel::Result<Json<Health>> {
    laravel::abort!(501, "POST /health is not implemented");
}

pub async fn ready() -> laravel::Result<Json<Readiness>> {
    laravel::abort!(501, "GET /ready is not implemented");
}

pub async fn metrics(
    Query(_query): Query<crate::dto::query::listing::Listing>,
) -> laravel::Result<Response> {
    laravel::abort!(501, "GET /metrics is not implemented");
}
