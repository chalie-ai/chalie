use crate::dto::query::listing::Listing;
use crate::dto::response::voice::{TranscriptionResponse, VoiceHealthResponse, VoiceStateResponse};
use laravel::prelude::*;

pub async fn health(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<VoiceHealthResponse>> {
    laravel::abort!(501, "GET /api/voice/health is not implemented");
}

pub async fn transcribe(
    Params(_id): Params<Option<String>>,
    _request: Request,
) -> laravel::Result<Json<TranscriptionResponse>> {
    laravel::abort!(501, "POST /api/voice/transcribe is not implemented");
}

pub async fn transcript(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<VoiceStateResponse>> {
    laravel::abort!(501, "GET /api/voice/transcript is not implemented");
}
