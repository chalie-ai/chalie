use serde::de::DeserializeOwned;
use tauri::{plugin::PluginApi, AppHandle, Runtime};

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<Stt<R>> {
    Ok(Stt(app.clone()))
}

pub struct Stt<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Stt<R> {
    pub fn start(&self, _channel: tauri::ipc::Channel<crate::TranscriptEvent>) -> crate::Result<()> {
        Err(crate::Error::Unsupported)
    }
    pub fn stop(&self) -> crate::Result<()> {
        Err(crate::Error::Unsupported)
    }
}
