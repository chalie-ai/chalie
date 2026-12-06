//! `/api/voice/*` — v1 `VoiceHealthAction`, `VoiceTranscribeAction`,
//! `VoiceTranscriptAction`.

use crate::dto::query::listing::Listing;
use crate::dto::response::voice::{TranscriptionResponse, VoiceHealthResponse, VoiceStateResponse};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/voice/health/{id?}` — v1 `VoiceHealthAction.get`,
/// `VoiceHealthResponse`.
pub async fn health(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<VoiceHealthResponse> {
    NotBuilt::new("GET /api/voice/health")
}

/// `POST /api/voice/transcribe/{id?}` — v1 `VoiceTranscribeAction.post`. v1
/// declares no `request_dto` and reads `request.files` directly
/// (`transcribe.py:32`), so the audio arrives as `multipart/form-data` and the
/// `Request` is taken last. `TranscriptionResponse`.
pub async fn transcribe(
    Params(_id): Params<Option<String>>,
    _request: Request,
) -> NotBuilt<TranscriptionResponse> {
    NotBuilt::new("POST /api/voice/transcribe")
}

/// `GET /api/voice/transcript/{id?}` — v1 `VoiceTranscript.get`,
/// `VoiceStateResponse`, with `200` (`audio/mpeg`), `202` and `409` documented on
/// the same verb.
pub async fn transcript(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<VoiceStateResponse> {
    NotBuilt::new("GET /api/voice/transcript")
}
