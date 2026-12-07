use crate::dto::query::listing::Listing;
use crate::dto::request::settings::PersonalityRequest;
use crate::dto::response::settings::PersonalityResponse;
use laravel::prelude::*;

pub async fn personality_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<PersonalityResponse>> {
    laravel::abort!(501, "GET /api/settings/personality is not implemented");
}

pub async fn personality_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<PersonalityRequest>,
) -> laravel::Result<Json<PersonalityResponse>> {
    laravel::abort!(501, "POST /api/settings/personality is not implemented");
}
