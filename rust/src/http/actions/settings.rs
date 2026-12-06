use crate::dto::query::listing::Listing;
use crate::dto::request::settings::PersonalityRequest;
use crate::dto::response::settings::PersonalityResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn personality_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<PersonalityResponse> {
    NotBuilt::new("GET /api/settings/personality")
}

pub async fn personality_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<PersonalityRequest>,
) -> NotBuilt<PersonalityResponse> {
    NotBuilt::new("POST /api/settings/personality")
}
