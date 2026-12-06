//! `/api/settings/personality` — v1 `PersonalityAction`
//! (`actions/settings/personality.py`).
//!
//! The `settings` slug has exactly one mounted controller in v1's table, and this
//! is the only action whose GET is documented `not_found = False`.

use crate::dto::query::listing::Listing;
use crate::dto::request::settings::PersonalityRequest;
use crate::dto::response::settings::PersonalityResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/settings/personality/{id?}` — v1 `PersonalityAction.get`,
/// `PersonalityResponse`.
pub async fn personality_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<PersonalityResponse> {
    NotBuilt::new("GET /api/settings/personality")
}

/// `POST /api/settings/personality/{id?}` — v1 `PersonalityAction.post`, body
/// `PersonalityRequest`, `PersonalityResponse`.
pub async fn personality_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<PersonalityRequest>,
) -> NotBuilt<PersonalityResponse> {
    NotBuilt::new("POST /api/settings/personality")
}
