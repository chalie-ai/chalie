use serde::de::DeserializeOwned;
use tauri::{
    ipc::Channel,
    plugin::{PluginApi, PluginHandle},
    AppHandle, Runtime,
};

use crate::models::*;

tauri::ios_plugin_binding!(init_plugin_stt);

pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<Stt<R>> {
    let handle = api.register_ios_plugin(init_plugin_stt)?;
    Ok(Stt { handle })
}

pub struct Stt<R: Runtime> {
    handle: PluginHandle<R>,
}

impl<R: Runtime> Stt<R> {
    pub async fn start(&self, channel: Channel<TranscriptEvent>) -> crate::Result<()> {
        self.handle
            .run_mobile_plugin("start", StartPayload { channel })
            .map_err(Into::into)
    }

    pub async fn stop(&self) -> crate::Result<TranscriptEvent> {
        self.handle
            .run_mobile_plugin::<TranscriptEvent>("stop", ())
            .map_err(Into::into)
    }
}
