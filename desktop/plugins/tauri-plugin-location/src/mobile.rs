use serde::de::DeserializeOwned;
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Runtime,
};

use crate::models::*;

tauri::ios_plugin_binding!(init_plugin_location);

pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<Location<R>> {
    let handle = api.register_ios_plugin(init_plugin_location)?;
    Ok(Location { handle })
}

pub struct Location<R: Runtime> {
    handle: PluginHandle<R>,
}

impl<R: Runtime> Location<R> {
    pub async fn current(&self) -> crate::Result<Position> {
        self.handle
            .run_mobile_plugin("current", ())
            .map_err(Into::into)
    }
}
