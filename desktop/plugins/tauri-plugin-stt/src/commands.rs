use tauri::{command, ipc::Channel, AppHandle, Runtime};

use crate::{Result, SttExt, TranscriptEvent};

#[command]
pub(crate) async fn start<R: Runtime>(
    app: AppHandle<R>,
    channel: Channel<TranscriptEvent>,
) -> Result<()> {
    app.stt().start(channel)
}

#[command]
pub(crate) async fn stop<R: Runtime>(app: AppHandle<R>) -> Result<()> {
    app.stt().stop()
}
