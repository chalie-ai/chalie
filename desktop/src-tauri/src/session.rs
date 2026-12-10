use tauri::{AppHandle, Manager, WebviewWindow};

use crate::config::{self, Credentials, Mode, Scheme, ServerAddress, ServerConfig};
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
    hand_over_session(window, address, session)?;
    config::write(
        window.app_handle(),
        &ServerConfig {
            address: address.clone(),
            mode,
            credentials: credentials.cloned(),
        },
    )?;
    navigate_to_server(window, address)?;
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
    window.set_cookie(cookie).map_err(|e| AppError::Webview {
        message: format!("the cookie was refused: {e}"),
    })?;
    confirm_cookie_stored(window, address.host())?;
    log::info!("cookie {SESSION_COOKIE_NAME} set for {}", address.host());
    Ok(())
}

fn navigate_to_server(window: &WebviewWindow, address: &ServerAddress) -> AppResult<()> {
    let url = address.base_url()?;
    log::info!("navigating main window to {url}");
    window.navigate(url).map_err(|e| AppError::Webview {
        message: format!("the navigation was refused: {e}"),
    })
}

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
