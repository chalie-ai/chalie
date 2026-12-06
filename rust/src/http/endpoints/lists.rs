//! `/api/lists` — v1 `Lists` (`endpoints/lists.py`). Full CRUD contract.

use crate::dto::query::listing::Listing;
use crate::dto::request::lists::ListRequest;
use crate::dto::response::lists::ListResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/lists/all` — v1 `get_all`, listing of `ListResponse`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<ListResponse>> {
    NotBuilt::new("GET /api/lists/all")
}

/// `GET /api/lists/{id}` — v1 `get`, single `ListResponse`.
pub async fn show(Params(_id): Params<String>) -> NotBuilt<ListResponse> {
    NotBuilt::new("GET /api/lists/{id}")
}

/// `POST /api/lists/{id}` — v1 `post`: create on the sentinel id `-1` (201),
/// update on a real id. Body `ListRequest`.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<ListRequest>,
) -> NotBuilt<ListResponse> {
    NotBuilt::new("POST /api/lists/{id}")
}

/// `DELETE /api/lists/{id}` — v1 `delete`.
pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<ListResponse> {
    NotBuilt::new("DELETE /api/lists/{id}")
}
