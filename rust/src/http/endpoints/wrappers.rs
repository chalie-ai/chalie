//! `/api/wrappers` — v1 `WrappersEndpoint` (`endpoints/wrappers.py`).
//!
//! `id_type = str` (a wrapper id is opaque), and only `post` is cookie-only —
//! a wrapper may read and revoke its own token but never mint one.

use crate::dto::query::listing::Listing;
use crate::dto::request::wrapper::WrapperCreate;
use crate::dto::response::wrapper::{Wrapper, WrapperCreated};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/wrappers/all` — v1 `get_all`, listing of `Wrapper`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<Wrapper>> {
    NotBuilt::new("GET /api/wrappers/all")
}

/// `GET /api/wrappers/{id}` — v1 `get`, single `Wrapper`.
pub async fn show(Params(_id): Params<String>) -> NotBuilt<Wrapper> {
    NotBuilt::new("GET /api/wrappers/{id}")
}

/// `POST /api/wrappers/{id}` — v1 `post`, body `WrapperCreate`; `405` unless the
/// id is the create sentinel `-1`. Answers `WrapperCreated`.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<WrapperCreate>,
) -> NotBuilt<WrapperCreated> {
    NotBuilt::new("POST /api/wrappers/{id}")
}

/// `DELETE /api/wrappers/{id}` — v1 `delete`.
pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<Wrapper> {
    NotBuilt::new("DELETE /api/wrappers/{id}")
}
