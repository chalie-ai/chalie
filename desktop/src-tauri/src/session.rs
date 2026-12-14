use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Url, WebviewWindow};
use tauri_plugin_web_auth::WebAuthExt;
use tokio::sync::Mutex as AsyncMutex;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};

use crate::config::{self, Mode, ServerAddress, ServerConfig};
use crate::error::{AppError, AppResult};
use crate::server::{self, Tokens};
use crate::watcher;
use crate::windows;

pub(crate) const MIN_SERVER_VERSION: &str = env!("CHALIE_MIN_SERVER_VERSION");

const DEVICE_PERMISSIONS: &[&str] = &["stt:default", "location:default", "allow-access-token"];
const VERIFIER_BYTES: usize = 32;
const STATE_BYTES: usize = 16;
const CACHED_TOKEN_MARGIN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct TokenCache(AsyncMutex<Option<CachedToken>>);

struct CachedToken {
    token: String,
    expires_at: Instant,
    address: ServerAddress,
}

pub(crate) async fn access_token(
    app: &AppHandle,
    rejected: Option<String>,
) -> AppResult<Option<String>> {
    let Some(cache) = app.try_state::<TokenCache>() else {
        return Ok(None);
    };
    let mut cached = cache.0.lock().await;
    let saved = match config::read(app) {
        Ok(Some(saved)) => saved,
        Ok(None) => {
            cached.take();
            return Ok(None);
        }
        Err(problem) => return Err(problem),
    };
    if let Some(entry) = cached.as_ref() {
        if entry.address == saved.address
            && entry.expires_at > Instant::now() + CACHED_TOKEN_MARGIN
            && rejected.as_deref() != Some(entry.token.as_str())
        {
            return Ok(Some(entry.token.clone()));
        }
    }
    let Some(refresh_token) = saved.refresh_token.clone() else {
        cached.take();
        return Ok(None);
    };
    let refreshed = saved.address;
    let tokens = match server::refresh_tokens(&refreshed, &refresh_token).await {
        Ok(tokens) => tokens,
        Err(AppError::TokenRejected) => {
            forget_token(app);
            cached.take();
            return Ok(None);
        }
        Err(problem) => return Err(problem),
    };
    let latest = match config::read(app) {
        Ok(Some(latest)) => latest,
        Ok(None) => {
            cached.take();
            return Ok(None);
        }
        Err(problem) => return Err(problem),
    };
    if latest.address != refreshed {
        log::info!("dropping the token refreshed for {refreshed}, the app now points at {}", latest.address);
        cached.take();
        return Ok(None);
    }
    let updated = ServerConfig {
        address: refreshed.clone(),
        mode: saved.mode,
        refresh_token: Some(tokens.refresh_token.clone()),
    };
    config::write(app, &updated)?;
    *cached = Some(CachedToken {
        token: tokens.access_token.clone(),
        expires_at: Instant::now() + Duration::from_secs(tokens.expires_in),
        address: refreshed,
    });
    Ok(Some(tokens.access_token))
}

pub(crate) async fn sign_in(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
) -> AppResult<()> {
    let verifier = random_token(VERIFIER_BYTES)?;
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());
    let state = random_token(STATE_BYTES)?;
    let url = server::sign_in_url(address, &state, &challenge)?;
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
    let tokens = server::exchange_code(address, &code, &verifier).await?;
    let saved = ServerConfig {
        address: address.clone(),
        mode,
        refresh_token: Some(tokens.refresh_token.clone()),
    };
    config::write(window.app_handle(), &saved)?;
    prime_token_cache(window.app_handle(), &saved.address, &tokens).await;
    let too_old = server_too_old(address).await;
    go_to_server(window, &saved.address, too_old)
}

async fn prime_token_cache(app: &AppHandle, address: &ServerAddress, tokens: &Tokens) {
    let Some(cache) = app.try_state::<TokenCache>() else {
        return;
    };
    let mut cached = cache.0.lock().await;
    *cached = Some(CachedToken {
        token: tokens.access_token.clone(),
        expires_at: Instant::now() + Duration::from_secs(tokens.expires_in),
        address: address.clone(),
    });
}

#[derive(Default)]
pub(crate) struct SignInOnce(AtomicBool);

pub(crate) fn page_loaded(window: &WebviewWindow, url: &Url) {
    let app = window.app_handle().clone();
    let Ok(Some(config)) = config::read(&app) else {
        return;
    };
    if !watcher::is_served_by(url, &config.address) || !watcher::is_login_page(url) {
        return;
    }
    if config.refresh_token.is_some() {
        return;
    }
    let Some(guard) = app.try_state::<SignInOnce>() else {
        return;
    };
    if guard.0.swap(true, Ordering::SeqCst) {
        return;
    }
    let address = config.address;
    let mode = config.mode;
    let window = window.clone();
    log::info!("opening the sign-in sheet at {address}");
    tauri::async_runtime::spawn(async move {
        if let Err(problem) = sign_in(&window, &address, mode).await {
            log::warn!("the sign-in at {address} ended cancelled or failed: {problem}");
        }
        if let Some(guard) = app.try_state::<SignInOnce>() {
            guard.0.store(false, Ordering::SeqCst);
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

fn forget_token(app: &AppHandle) {
    let Ok(Some(mut saved)) = config::read(app) else {
        return;
    };
    saved.refresh_token = None;
    if let Err(problem) = config::write(app, &saved) {
        log::warn!("the stored refresh token could not be dropped: {problem}");
    }
}

fn random_token(length: usize) -> AppResult<String> {
    let mut bytes = vec![0u8; length];
    getrandom::fill(&mut bytes).map_err(|e| AppError::Config {
        message: format!("the app could not get random bytes: {e}"),
    })?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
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

pub(crate) fn navigate_to_server(window: &WebviewWindow, address: &ServerAddress) -> AppResult<()> {
    let url = address.base_url()?;
    allow_server_device_features(window.app_handle(), &url);
    log::info!("navigating main window to {url}");
    windows::replace_page(window, &url).map_err(|e| AppError::Webview {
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