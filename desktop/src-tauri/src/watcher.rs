use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Url, WebviewWindow};

use crate::config::{self, ServerAddress, ServerConfig};
#[cfg(desktop)]
use crate::error::AppError;
#[cfg(desktop)]
use crate::install::{self, InstallState, Plan};
use crate::server::{SessionCookie, SESSION_COOKIE_NAME};
use crate::session;
use crate::windows;

const RETURN_CHECK_WAIT: Duration = if cfg!(mobile) {
    Duration::ZERO
} else {
    Duration::from_secs(60)
};

pub(crate) const MAIN_WINDOW: &str = "main";

const LOGIN_PATH: &str = "/login";

#[derive(Default)]
struct SessionWatcher {
    wizard_page: Option<Url>,
    checked_when: Mutex<Option<Instant>>,
}

impl SessionWatcher {
    fn due_to_check(&self) -> bool {
        let now = Instant::now();
        let mut checked = self
            .checked_when
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if checked.is_some_and(|then| now < then + RETURN_CHECK_WAIT) {
            return false;
        }
        *checked = Some(now);
        true
    }
}

pub(crate) fn install(app: &AppHandle) {
    let watcher = Arc::new(SessionWatcher {
        wizard_page: page_at_launch(app),
        ..SessionWatcher::default()
    });
    if !app.manage(Arc::clone(&watcher)) {
        log::warn!("the session watcher is already installed, so a second one is not started");
    }
}

pub(crate) fn came_back(app: &AppHandle) {
    let Some(watcher) = watcher_of(app) else {
        return;
    };
    if !watcher.due_to_check() {
        return;
    }
    let checking = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(config) = saved_config(&checking) else {
            return;
        };
        let Some(window) = checking.get_webview_window(MAIN_WINDOW) else {
            return;
        };
        show_update_notice(&window, &config.address).await;
    });
}

#[cfg(desktop)]
pub(crate) async fn maybe_start_native(
    window: &WebviewWindow,
    config: &ServerConfig,
    problem: &AppError,
) {
    let Some(plan) = Plan::for_this_mac() else {
        return;
    };
    if !plan.is_stopped_local(config, problem) {
        return;
    }
    let app = window.app_handle();
    let state = app.state::<InstallState>();
    log::info!(
        "{} is not answering, and this Mac's own Chalie is installed; starting it",
        config.address
    );
    match install::start_installed_chalie(app, &plan, &state, false, &config.address).await {
        Ok(()) => {
            log::info!("{} was started, so the window will be reloaded", config.address);
            if let Err(problem) = window.reload() {
                log::warn!("the window could not be reloaded: {problem}");
            }
        }
        Err(start_failure) => {
            log::warn!("{} could not be started: {start_failure}", config.address);
        }
    }
}

async fn show_update_notice(window: &WebviewWindow, address: &ServerAddress) -> bool {
    if !window.url().is_ok_and(|url| is_served_by(&url, address)) {
        return false;
    }
    if !session::server_too_old(address).await {
        return false;
    }
    if let Err(problem) = windows::show_server_update(window) {
        log::warn!("the server update notice could not be shown: {problem}");
    }
    true
}

pub(crate) async fn held_session(
    window: &WebviewWindow,
    address: &ServerAddress,
) -> Option<SessionCookie> {
    let url = match address.base_url() {
        Ok(url) => url,
        Err(problem) => {
            log::warn!("the saved address cannot be turned into a URL: {problem}");
            return None;
        }
    };
    #[cfg(not(target_os = "ios"))]
    let cookies = window.cookies_for_url(url);
    #[cfg(target_os = "ios")]
    let cookies = crate::cookies::cookies_for(window, &url).await;
    let cookies = match cookies {
        Ok(cookies) => cookies,
        Err(problem) => {
            log::warn!("the window's cookies for {address} could not be read: {problem}");
            return None;
        }
    };
    cookies
        .into_iter()
        .find(|cookie| cookie.name() == SESSION_COOKIE_NAME)
        .map(SessionCookie::from_cookie)
}

fn page_at_launch(app: &AppHandle) -> Option<Url> {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        log::warn!("there is no {MAIN_WINDOW} window, so the session watcher has none to keep");
        return None;
    };
    match window.url() {
        Ok(url) => Some(url),
        Err(problem) => {
            log::warn!("the app's own page could not be read at startup: {problem}");
            None
        }
    }
}

pub(crate) fn wizard_page(app: &AppHandle) -> Option<Url> {
    watcher_of(app).and_then(|watcher| watcher.wizard_page.clone())
}

fn watcher_of(app: &AppHandle) -> Option<Arc<SessionWatcher>> {
    app.try_state::<Arc<SessionWatcher>>()
        .map(|state| Arc::clone(state.inner()))
}

fn saved_config(app: &AppHandle) -> Option<ServerConfig> {
    match config::read(app) {
        Ok(config) => config,
        Err(problem) => {
            log::warn!("the session watcher cannot read the saved configuration: {problem}");
            None
        }
    }
}

pub(crate) fn is_served_by(url: &Url, address: &ServerAddress) -> bool {
    url.scheme() == address.scheme().as_str()
        && url.host_str() == Some(address.host())
        && url.port_or_known_default() == Some(address.port())
}

pub(crate) fn is_login_page(url: &Url) -> bool {
    url.path().starts_with(LOGIN_PATH)
}