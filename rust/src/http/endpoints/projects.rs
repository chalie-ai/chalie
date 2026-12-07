use crate::dto::query::listing::Listing;
use crate::dto::request::projects::ProjectRequest;
use crate::dto::response::projects::ProjectResponse;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<ProjectResponse>>> {
    laravel::abort!(501, "GET /api/projects/all is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ProjectRequest>,
) -> laravel::Result<Json<ProjectResponse>> {
    laravel::abort!(501, "POST /api/projects/{{id}} is not implemented");
}
