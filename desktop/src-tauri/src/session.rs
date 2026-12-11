use tauri::webview::Cookie;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::config::{self, Credentials, Mode, Scheme, ServerAddress, ServerConfig};
#[cfg(target_os = "ios")]
use crate::cookies;
use crate::error::{AppError, AppResult};
use crate::server::{self, SessionCookie, SESSION_COOKIE_NAME};
use crate::watcher;

pub(crate) async fn connect_and_show(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
    credentials: &Credentials,
) -> AppResult<()> {
    let session = server::login(address, credentials).await?;
    show(window, address, mode, Some(credentials), &session)
}

pub(crate) async fn enter_without_credentials(
    window: &WebviewWindow,
    address: &ServerAddress,
    mode: Mode,
) -> AppResult<bool> {
    let Some(session) = server::already_let_in(address).await? else {
        return Ok(false);
    };
    show(window, address, mode, None, &session)?;
    Ok(true)
}

pub(crate) fn show(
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
    hand_over_session(window, address, session, move |window| {
        config::write(window.app_handle(), &saved)?;
        navigate_to_server(window, &saved.address)
    })?;
    watcher::arm(window.app_handle(), address);
    Ok(())
}

pub(crate) fn stored_login(app: &AppHandle) -> AppResult<Option<Credentials>> {
    Ok(config::read(app)?.and_then(|config| config.credentials))
}

pub(crate) fn hand_over_session(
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
    cookie.unset_expires();
    cookie.set_max_age(None);
    store_session_cookie(window, address, cookie, then)
}

#[cfg(not(target_os = "ios"))]
fn store_session_cookie(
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
fn store_session_cookie(
    window: &WebviewWindow,
    address: &ServerAddress,
    cookie: Cookie<'static>,
    then: impl FnOnce(&WebviewWindow) -> AppResult<()> + Send + 'static,
) -> AppResult<()> {
    let host = address.host().to_string();
    cookies::store(window, &cookie, move |window| {
        log::info!("cookie {SESSION_COOKIE_NAME} set for {host}");
        if let Err(problem) = then(window) {
            log::warn!("{host} took the session, but the window was not put on it: {problem}");
        }
    })
}

fn navigate_to_server(window: &WebviewWindow, address: &ServerAddress) -> AppResult<()> {
    let url = address.base_url()?;
    log::info!("navigating main window to {url}");
    window.navigate(url).map_err(|e| AppError::Webview {
        message: format!("the navigation was refused: {e}"),
    })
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
