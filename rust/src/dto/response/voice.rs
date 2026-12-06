//! v1: `backend/api/response/voice.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct VoiceHealthResponse {
    pub status: String,
    pub reason: Option<String>,
    pub missing: Option<Vec<String>>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceStateResponse {
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TranscriptionResponse {
    pub text: String,
}
