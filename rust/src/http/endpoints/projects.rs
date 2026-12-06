use crate::dto::query::listing::Listing;
use crate::dto::request::projects::ProjectRequest;
use crate::dto::response::projects::ProjectResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<ProjectResponse>> {
    NotBuilt::new("GET /api/projects/all")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ProjectRequest>,
) -> NotBuilt<ProjectResponse> {
    NotBuilt::new("POST /api/projects/{id}")
}
