use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Runtime,
};

tauri::ios_plugin_binding!(init_plugin_web_auth);

pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<WebAuth<R>> {
    let handle = api
        .register_ios_plugin(init_plugin_web_auth)
        .map_err(|error| crate::Error::Failed(error.to_string()))?;
    Ok(WebAuth { handle })
}

pub struct WebAuth<R: Runtime> {
    handle: PluginHandle<R>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthenticateArgs<'a> {
    url: &'a str,
    callback_scheme: &'a str,
}

#[derive(Deserialize)]
struct Callback {
    url: String,
}

impl<R: Runtime> WebAuth<R> {
    pub async fn authenticate(&self, url: &str, callback_scheme: &str) -> crate::Result<String> {
        let callback: Callback = self
            .handle
            .run_mobile_plugin_async(
                "authenticate",
                AuthenticateArgs {
                    url,
                    callback_scheme,
                },
            )
            .await?;
        Ok(callback.url)
    }
}
