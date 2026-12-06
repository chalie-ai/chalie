use crate::dto::query::listing::Listing;
use crate::dto::request::wrapper::WrapperCreate;
use crate::dto::response::wrapper::{Wrapper, WrapperCreated};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<Wrapper>> {
    NotBuilt::new("GET /api/wrappers/all")
}

pub async fn show(Params(_id): Params<String>) -> NotBuilt<Wrapper> {
    NotBuilt::new("GET /api/wrappers/{id}")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<WrapperCreate>,
) -> NotBuilt<WrapperCreated> {
    NotBuilt::new("POST /api/wrappers/{id}")
}

pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<Wrapper> {
    NotBuilt::new("DELETE /api/wrappers/{id}")
}
