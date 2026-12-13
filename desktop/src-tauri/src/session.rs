#[cfg(target_os = "ios")]
use std::collections::HashSet;
#[cfg(target_os = "ios")]
use std::sync::Mutex;
#[cfg(target_os = "ios")]
use tauri::webview::cookie::time::OffsetDateTime;
use tauri::webview::Cookie;
use tauri::{AppHandle, Manager, Url, WebviewWindow};

use crate::config::{self, Credentials, Mode, Scheme, ServerAddress, ServerConfig};
#[cfg(target_os = "ios")]
use crate::cookies;
use crate::error::{AppError, AppResult};
use crate::server::{self, SessionCookie, SESSION_COOKIE_NAME};
use crate::watcher;
use crate::windows;

pub(crate) async fn connect_and_show(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
    credentials: &Credentials,
) -> AppResult<()> {
    let session = server::login(address, credentials).await?;
    show(window, address, mode, Some(credentials), &session).await
}

pub(crate) async fn enter_without_credentials(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
) -> AppResult<bool> {
    let Some(session) = server::already_let_in(address).await? else {
        return Ok(false);
    };
    show(window, address, mode, None, &session).await?;
    Ok(true)
}

pub(crate) async fn show(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
    credentials: Option<&Credentials>,
    session: &SessionCookie,
) -> AppResult<()> {
    let saved = ServerConfig {
        address: address.clone(),
        mode,
        credentials: credentials.cloned(),
    };
    let mismatch = versions_mismatch(window.app_handle(), address).await;
    hand_over_session(window, address, session, move |window| {
        config::write(window.app_handle(), &saved)?;
        go_to_server(window, &saved.address, mismatch)
    })
    .await?;
    watcher::arm(window.app_handle(), address);
    Ok(())
}

pub(crate) async fn enter(window: &WebviewWindow, address: &ServerAddress) -> AppResult<()> {
    let mismatch = versions_mismatch(window.app_handle(), address).await;
    go_to_server(window, address, mismatch)
}

fn go_to_server(window: &WebviewWindow, address: &ServerAddress, mismatch: bool) -> AppResult<()> {
    if mismatch {
        return windows::show_version_mismatch(window);
    }
    navigate_to_server(window, address)
}

pub(crate) async fn versions_mismatch(app: &AppHandle, address: &ServerAddress) -> bool {
    let installed = app.package_info().version.to_string();
    let server = match server::version(address).await {
        Ok(version) => version,
        Err(problem) => {
            log::info!("{address} did not say its version, so nothing is assumed: {problem}");
            return false;
        }
    };
    if !server::versions_differ(&installed, &server) {
        return false;
    }
    log::info!("this app is {installed} and {address} is {server}");
    true
}

pub(crate) fn stored_login(app: &AppHandle) -> AppResult<Option<Credentials>> {
    Ok(config::read(app)?.and_then(|config| config.credentials))
}

pub(crate) async fn hand_over_session(
    window: &WebviewWindow,
    address: &ServerAddress,
    session: &SessionCookie,
    then: impl FnOnce(&WebviewWindow) -> AppResult<()> + Send + 'static,
) -> AppResult<()> {
    if address.scheme() == Scheme::Http && session.cookie().secure() == Some(true) {
        return Err(AppError::Webview {
            message: format!(
                "the server marked the {SESSION_COOKIE_NAME} cookie Secure, so the window \
                 would keep it but never send it back over http and the Chalie interface \
                 would load signed out"
            ),
        });
    }
    let mut cookie = session.cookie().clone();
    cookie.set_domain(address.host().to_string());
    #[cfg(not(target_os = "ios"))]
    {
        cookie.unset_expires();
        cookie.set_max_age(None);
    }
    #[cfg(target_os = "ios")]
    if let Some(max_age) = cookie.max_age() {
        cookie.set_expires(OffsetDateTime::now_utc() + max_age);
        cookie.set_max_age(None);
    }
    store_session_cookie(window, address, cookie, then).await
}

#[cfg(not(target_os = "ios"))]
async fn store_session_cookie(
    window: &WebviewWindow,
    address: &ServerAddress,
    cookie: Cookie<'static>,
    then: impl FnOnce(&WebviewWindow) -> AppResult<()>,
) -> AppResult<()> {
    window.set_cookie(cookie).map_err(|e| AppError::Webview {
        message: format!("the cookie was refused: {e}"),
    })?;
    confirm_cookie_stored(window, address.host())?;
    log::info!("cookie {SESSION_COOKIE_NAME} set for {}", address.host());
    then(window)
}

#[cfg(target_os = "ios")]
async fn store_session_cookie(
    window: &WebviewWindow,
    address: &ServerAddress,
    cookie: Cookie<'static>,
    then: impl FnOnce(&WebviewWindow) -> AppResult<()> + Send + 'static,
) -> AppResult<()> {
    let host = address.host().to_string();
    cookies::store(window, &cookie).await?;
    log::info!("cookie {SESSION_COOKIE_NAME} set for {host}");
    then(window)
}

pub(crate) fn navigate_to_server(window: &WebviewWindow, address: &ServerAddress) -> AppResult<()> {
    let url = address.base_url()?;
    allow_server_device_features(window.app_handle(), &url);
    log::info!("navigating main window to {url}");
    window.navigate(url).map_err(|e| AppError::Webview {
        message: format!("the navigation was refused: {e}"),
    })
}

#[derive(Default)]
#[cfg(target_os = "ios")]
pub(crate) struct DeviceOrigins(Mutex<HashSet<String>>);

#[cfg(target_os = "ios")]
pub(crate) fn allow_server_device_features(app: &AppHandle, url: &Url) {
    let source = url.origin();
    if !source.is_tuple() {
        return;
    }
    let origin = source.ascii_serialization();
    let Some(granted) = app.try_state::<DeviceOrigins>() else {
        return;
    };
    let Ok(mut origins) = granted.0.lock() else {
        return;
    };
    if !origins.insert(origin.clone()) {
        return;
    }
    drop(origins);
    let slug: String = origin.chars().filter(char::is_ascii_alphanumeric).collect();
    let capability = tauri::ipc::CapabilityBuilder::new(format!("device-{slug}"))
        .remote(format!("{origin}/*"))
        .window(watcher::MAIN_WINDOW)
        .permission("stt:default")
        .permission("location:default");
    match app.add_capability(capability) {
        Ok(()) => log::info!("{origin} may use this iPhone's dictation and location"),
        Err(problem) => log::warn!("{origin} was not allowed dictation and location: {problem}"),
    }
}

#[cfg(not(target_os = "ios"))]
pub(crate) fn allow_server_device_features(_app: &AppHandle, _url: &Url) {}

#[cfg(not(target_os = "ios"))]
fn confirm_cookie_stored(window: &WebviewWindow, host: &str) -> AppResult<()> {
    let stored = window.cookies().map_err(|e| AppError::Webview {
        message: format!("the cookie store could not be read back: {e}"),
    })?;
    if stored
        .iter()
        .any(|cookie| cookie.name() == SESSION_COOKIE_NAME && cookie.domain() == Some(host))
    {
        return Ok(());
    }
    Err(AppError::Webview {
        message: format!("the webview did not keep the {SESSION_COOKIE_NAME} cookie for {host}"),
    })
}
