use crate::dto::query::listing::Listing;
use crate::dto::response::voice::{TranscriptionResponse, VoiceHealthResponse, VoiceStateResponse};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn health(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<VoiceHealthResponse> {
    NotBuilt::new("GET /api/voice/health")
}

pub async fn transcribe(
    Params(_id): Params<Option<String>>,
    _request: Request,
) -> NotBuilt<TranscriptionResponse> {
    NotBuilt::new("POST /api/voice/transcribe")
}

pub async fn transcript(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<VoiceStateResponse> {
    NotBuilt::new("GET /api/voice/transcript")
}
