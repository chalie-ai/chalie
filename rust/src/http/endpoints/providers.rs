use crate::dto::query::listing::Listing;
use crate::dto::request::provider::ProviderRequest;
use crate::dto::response::provider::Provider;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<Provider>> {
    NotBuilt::new("GET /api/providers/all")
}

pub async fn show(Params(_id): Params<String>) -> NotBuilt<Provider> {
    NotBuilt::new("GET /api/providers/{id}")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ProviderRequest>,
) -> NotBuilt<Provider> {
    NotBuilt::new("POST /api/providers/{id}")
}

pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/providers/{id}")
}
