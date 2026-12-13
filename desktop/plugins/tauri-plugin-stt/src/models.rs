use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

#[derive(Clone, Serialize, Deserialize)]
pub struct TranscriptEvent {
    pub text: String,
}

#[derive(Serialize)]
pub struct StartPayload {
    pub channel: Channel<TranscriptEvent>,
}
