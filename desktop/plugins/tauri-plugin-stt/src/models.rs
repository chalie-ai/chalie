use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

#[derive(Clone, Serialize, Deserialize)]
pub struct TranscriptEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f32>,
}

#[derive(Serialize)]
pub struct StartPayload {
    pub channel: Channel<TranscriptEvent>,
}
