use serde::de::DeserializeOwned;
use tauri::{plugin::PluginApi, AppHandle, Runtime};

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<Location<R>> {
    Ok(Location(app.clone()))
}

pub struct Location<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Location<R> {
    pub fn current(&self) -> crate::Result<crate::Position> {
        Err(crate::Error::Unsupported)
    }
}
