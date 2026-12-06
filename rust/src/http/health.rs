use crate::dto::contract::health::{ClientTelemetry, Health};
use crate::dto::contract::readiness::Readiness;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn health() -> NotBuilt<Health> {
    NotBuilt::new("GET /health")
}

pub async fn health_post(Valid(_body): Valid<ClientTelemetry>) -> NotBuilt<Health> {
    NotBuilt::new("POST /health")
}

pub async fn ready() -> NotBuilt<Readiness> {
    NotBuilt::new("GET /ready")
}

pub async fn metrics(Query(_query): Query<crate::dto::query::listing::Listing>) -> NotBuilt<()> {
    NotBuilt::new("GET /metrics")
}
