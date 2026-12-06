//! `/api/projects` — v1 `Projects` (`endpoints/projects.py`).
//!
//! Lists and creates only: there is no `get` and no `delete`, and a project is
//! never updated, so `POST /api/projects/{id}` with a real id takes the base
//! contract's 405. `id_type = int`.

use crate::dto::query::listing::Listing;
use crate::dto::request::projects::ProjectRequest;
use crate::dto::response::projects::ProjectResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/projects/all` — v1 `get_all`, listing of `ProjectResponse`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<ProjectResponse>> {
    NotBuilt::new("GET /api/projects/all")
}

/// `POST /api/projects/{id}` — v1 `post`, create on the sentinel `-1` (201).
/// Body `ProjectRequest`; `409 "A project with that name already exists"`.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ProjectRequest>,
) -> NotBuilt<ProjectResponse> {
    NotBuilt::new("POST /api/projects/{id}")
}
