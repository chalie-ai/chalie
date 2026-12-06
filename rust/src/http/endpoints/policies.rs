//! `/api/policies` — v1 `PoliciesEndpoint` (`endpoints/policies.py`).
//!
//! `id_type = str` — a policy is keyed by its action name.

use crate::dto::query::listing::Listing;
use crate::dto::request::policies::PolicyUpsertRequest;
use crate::dto::response::policies::PolicyResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/policies/all` — v1 `get_all`, listing of `PolicyResponse`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<PolicyResponse>> {
    NotBuilt::new("GET /api/policies/all")
}

/// `POST /api/policies/{id}` — v1 `post`, body `PolicyUpsertRequest`.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<PolicyUpsertRequest>,
) -> NotBuilt<PolicyResponse> {
    NotBuilt::new("POST /api/policies/{id}")
}
