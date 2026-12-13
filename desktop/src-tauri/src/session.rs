use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
#[cfg(target_os = "ios")]
use tauri::webview::cookie::time::OffsetDateTime;
use tauri::webview::Cookie;
use tauri::{AppHandle, Manager, Url, WebviewWindow};
use tauri_plugin_web_auth::WebAuthExt;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};

use crate::config::{self, Mode, Scheme, ServerAddress, ServerConfig};
#[cfg(target_os = "ios")]
use crate::cookies;
use crate::error::{AppError, AppResult};
use crate::server::{self, SessionCookie, SESSION_COOKIE_NAME, VaultState};
use crate::watcher;
use crate::windows;

pub(crate) const MIN_SERVER_VERSION: &str = env!("CHALIE_MIN_SERVER_VERSION");

const DEVICE_PERMISSIONS: &[&str] = &["stt:default", "location:default"];
const VERIFIER_BYTES: usize = 32;
const STATE_BYTES: usize = 16;

pub(crate) async fn sign_in(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
) -> AppResult<()> {
    let token = authorize(window, address, mode).await?;
    enter_with_token(window, address, mode, token).await
}

async fn authorize(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
) -> AppResult<String> {
    let verifier = random_token(VERIFIER_BYTES)?;
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());
    let state = random_token(STATE_BYTES)?;
    let url = server::authorize_url(address, &state, &challenge, &device_name());
    let callback = window
        .web_auth()
        .authenticate(&url, server::CALLBACK_SCHEME)
        .await
        .map_err(|problem| match problem {
            tauri_plugin_web_auth::Error::Cancelled => AppError::SignInCancelled,
            other => AppError::SignInFailed {
                message: other.to_string(),
            },
        })?;
    let (code, returned_state) = callback_parts(&callback)?;
    if returned_state != state {
        return Err(AppError::SignInFailed {
            message: "the sign-in came back with a different state".to_string(),
        });
    }
    let token = server::device_token(address, &code, &verifier).await?;
    let saved = ServerConfig {
        address: address.clone(),
        mode,
        token: Some(token.clone()),
    };
    config::write(window.app_handle(), &saved)?;
    Ok(token)
}

pub(crate) async fn enter_with_token(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
    token: String,
) -> AppResult<()> {
    let mut token = token;
    let (session, _vault_state) = loop {
        match server::device_session(address, &token).await {
            Ok(granted) => break granted,
            Err(AppError::TokenRejected) => {
                forget_token(window.app_handle());
                token = authorize(window, address, mode).await?;
            }
            Err(problem) => return Err(problem),
        }
    };
    let too_old = server_too_old(address).await;
    let saved = ServerConfig {
        address: address.clone(),
        mode,
        token: Some(token),
    };
    hand_over_session(window, address, &session, move |window| {
        config::write(window.app_handle(), &saved)?;
        go_to_server(window, &saved.address, too_old)
    })
    .await?;
    Ok(())
}

#[derive(Default)]
pub(crate) struct PageExchange(AtomicBool);

pub(crate) fn page_loaded(window: &WebviewWindow, url: &Url) {
    let app = window.app_handle().clone();
    let Ok(Some(config)) = config::read(&app) else {
        return;
    };
    if !watcher::is_served_by(url, &config.address) || !watcher::is_login_page(url) {
        return;
    }
    let Some(token) = config.token.clone() else {
        return;
    };
    let Some(exchange) = app.try_state::<PageExchange>() else {
        return;
    };
    if exchange.0.swap(true, Ordering::SeqCst) {
        return;
    }
    let root = match config.address.base_url() {
        Ok(root) => root,
        Err(problem) => {
            log::warn!("the saved address cannot be turned into a URL: {problem}");
            exchange.0.store(false, Ordering::SeqCst);
            return;
        }
    };
    let destination = next_page(url, &config.address).unwrap_or(root);
    let address = config.address;
    let mode = config.mode;
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        match server::device_session(&address, &token).await {
            Ok((session, VaultState::Unlocked)) => {
                hand_over(&window, &address, &session, Some(destination)).await;
            }
            Ok((session, _other)) => {
                hand_over(&window, &address, &session, None).await;
            }
            Err(AppError::TokenRejected) => {
                forget_token(&app);
                if let Err(problem) = sign_in(&window, &address, mode).await {
                    match problem {
                        AppError::SignInCancelled => {
                            log::info!("the sign-in sheet was cancelled")
                        }
                        other => {
                            log::warn!("signing in after the token was rejected failed: {other}")
                        }
                    }
                }
            }
            Err(problem) => log::warn!("the token could not be traded for a session: {problem}"),
        }
        if let Some(exchange) = app.try_state::<PageExchange>() {
            exchange.0.store(false, Ordering::SeqCst);
        }
    });
}

#[cfg(desktop)]
pub(crate) fn page_started(window: &WebviewWindow, url: &Url) {
    let app = window.app_handle().clone();
    let window = window.clone();
    let url = url.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(Some(config)) = config::read(&app) else {
            return;
        };
        if config.mode != Mode::Local || !watcher::is_served_by(&url, &config.address) {
            return;
        }
        let problem = match server::probe(&config.address).await {
            Ok(_) => return,
            Err(problem) => problem,
        };
        watcher::maybe_start_native(&window, &config, &problem).await;
    });
}

fn next_page(url: &Url, address: &ServerAddress) -> Option<Url> {
    let next = url
        .query_pairs()
        .find(|(key, _)| key == "next")
        .map(|(_, value)| value.into_owned())?;
    let joined = url.join(&next).ok()?;
    watcher::is_served_by(&joined, address).then_some(joined)
}

async fn hand_over(
    window: &WebviewWindow,
    address: &ServerAddress,
    session: &SessionCookie,
    target: Option<Url>,
) {
    let saved = address.clone();
    let handed = hand_over_session(window, address, session, move |window| {
        if let Some(target) = target {
            allow_server_device_features(window.app_handle(), &target);
            if let Err(problem) = window.navigate(target) {
                log::warn!("the window could not go to the next page: {problem}");
            }
        }
        Ok(())
    })
    .await;
    if let Err(problem) = handed {
        log::warn!(
            "the fresh session for {saved} could not be handed to the window: {problem}"
        );
    }
}

pub(crate) fn forget_token(app: &AppHandle) {
    let Ok(Some(mut saved)) = config::read(app) else {
        return;
    };
    saved.token = None;
    if let Err(problem) = config::write(app, &saved) {
        log::warn!("the stored token could not be dropped: {problem}");
    }
}

fn random_token(length: usize) -> AppResult<String> {
    let mut bytes = vec![0u8; length];
    getrandom::fill(&mut bytes).map_err(|e| AppError::Config {
        message: format!("the app could not get random bytes: {e}"),
    })?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn device_name() -> String {
    format!("Chalie on {}", machine_name())
}

#[cfg(target_os = "ios")]
fn machine_name() -> String {
    "iPhone".to_string()
}

#[cfg(not(target_os = "ios"))]
fn machine_name() -> String {
    let mut name = [0 as libc::c_char; 256];
    if unsafe { libc::gethostname(name.as_mut_ptr(), name.len()) } == 0 {
        let said = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }.to_string_lossy();
        if !said.is_empty() {
            return said.into_owned();
        }
    }
    "this device".to_string()
}

fn callback_parts(callback: &str) -> AppResult<(String, String)> {
    let url = Url::parse(callback).map_err(|e| AppError::SignInFailed {
        message: format!("the sign-in sheet came back with an unreadable address: {e}"),
    })?;
    let mut code = None;
    let mut state = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value.into_owned()),
            _ => {}
        }
    }
    let (Some(code), Some(state)) = (code, state) else {
        return Err(AppError::SignInFailed {
            message: "the sign-in came back without a code and a state".to_string(),
        });
    };
    Ok((code, state))
}

pub(crate) async fn enter(window: &WebviewWindow, address: &ServerAddress) -> AppResult<()> {
    let too_old = server_too_old(address).await;
    go_to_server(window, address, too_old)
}

fn go_to_server(window: &WebviewWindow, address: &ServerAddress, too_old: bool) -> AppResult<()> {
    if too_old {
        return windows::show_server_update(window);
    }
    navigate_to_server(window, address)
}

pub(crate) async fn server_too_old(address: &ServerAddress) -> bool {
    let server = match server::version(address).await {
        Ok(version) => version,
        Err(problem) => {
            log::info!("{address} did not say its version, so nothing is assumed: {problem}");
            return false;
        }
    };
    if !server::is_below(&server, MIN_SERVER_VERSION) {
        return false;
    }
    log::info!("{address} is {server}, below the {MIN_SERVER_VERSION} this app needs");
    true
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
pub(crate) struct DeviceOrigins(Mutex<HashSet<String>>);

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
    let capability = DEVICE_PERMISSIONS.iter().fold(
        tauri::ipc::CapabilityBuilder::new(format!("device-{slug}"))
            .remote(format!("{origin}/*"))
            .window(watcher::MAIN_WINDOW),
        |capability, permission| capability.permission(*permission),
    );
    match app.add_capability(capability) {
        Ok(()) => log::info!("{origin} may use {DEVICE_PERMISSIONS:?} on this device"),
        Err(problem) => log::warn!("{origin} was not allowed {DEVICE_PERMISSIONS:?}: {problem}"),
    }
}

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
