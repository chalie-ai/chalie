use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Url, WebviewWindow};
use tokio::time::sleep;

use crate::config::{self, ServerAddress, ServerConfig};
use crate::error::AppError;
#[cfg(desktop)]
use crate::install::{self, InstallState, Plan};
use crate::server::{self, SessionCookie, SESSION_COOKIE_NAME};
use crate::session;
use crate::windows;

const CHECK_INTERVAL: Duration = Duration::from_secs(15);

const RETURN_CHECK_WAIT: Duration = if cfg!(mobile) {
    Duration::ZERO
} else {
    Duration::from_secs(60)
};

const RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(60);

pub(crate) const MAIN_WINDOW: &str = "main";

const LOGIN_PATH: &str = "/login";

#[derive(Default)]
struct SessionWatcher {
    armed: AtomicBool,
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
        return;
    }
    tauri::async_runtime::spawn(
        Watch {
            app: app.clone(),
            watcher,
            answering: true,
            failing_login: false,
            hold_off_until: None,
            #[cfg(desktop)]
            plan: Plan::for_this_mac(),
        }
        .run(),
    );
}

pub(crate) fn arm(app: &AppHandle, address: &ServerAddress) {
    let Some(watcher) = watcher_of(app) else {
        return;
    };
    if !watcher.armed.swap(true, Ordering::SeqCst) {
        log::info!("watching the session for {address}");
    }
}

pub(crate) fn disarm(app: &AppHandle) {
    let Some(watcher) = watcher_of(app) else {
        return;
    };
    if watcher.armed.swap(false, Ordering::SeqCst) {
        log::info!("no longer watching the session");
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
        show_version_notice(&checking, &window, &config.address).await;
    });
}

struct Watch {
    app: AppHandle,
    watcher: Arc<SessionWatcher>,
    answering: bool,
    failing_login: bool,
    hold_off_until: Option<Instant>,
    #[cfg(desktop)]
    plan: Option<Plan>,
}

impl Watch {
    async fn run(mut self) {
        log::info!(
            "the session watcher checks every {}s",
            CHECK_INTERVAL.as_secs()
        );
        loop {
            sleep(CHECK_INTERVAL).await;
            if !self.watcher.armed.load(Ordering::SeqCst) {
                continue;
            }
            self.check().await;
        }
    }

    async fn check(&mut self) {
        let Some(config) = saved_config(&self.app) else {
            return;
        };
        let Some(window) = self.app.get_webview_window(MAIN_WINDOW) else {
            log::warn!("the session watcher has no {MAIN_WINDOW} window to keep signed in");
            return;
        };
        let held = held_session(&window, &config.address).await;
        match server::status_with_session(&config.address, held.as_ref()).await {
            Err(problem) => {
                if self.answering {
                    self.answering = false;
                    log::info!(
                        "{} is not answering, waiting for it to come back: {problem}",
                        config.address
                    );
                }
                #[cfg(desktop)]
                self.maybe_start_native(&window, &config, &problem).await;
            }
            Ok(status) => {
                if !self.answering {
                    self.answering = true;
                    log::info!("{} is answering again", config.address);
                }
                if show_version_notice(&self.app, &window, &config.address).await {
                    return;
                }
                if !status.has_session {
                    self.recover(&window, &config).await;
                }
            }
        }
    }

    #[cfg(desktop)]
    async fn maybe_start_native(
        &mut self,
        window: &WebviewWindow,
        config: &ServerConfig,
        problem: &AppError,
    ) {
        let Some(plan) = &self.plan else {
            return;
        };
        if !plan.is_stopped_local(config, problem) {
            return;
        }
        let state = self.app.state::<InstallState>();
        log::info!(
            "{} is not answering, and this Mac's own Chalie is installed; starting it",
            config.address
        );
        match install::start_installed_chalie(&self.app, plan, &state, false, &config.address).await
        {
            Ok(()) => {
                log::info!("{} was started; signing in", config.address);
                self.recover(window, config).await;
            }
            Err(start_failure) => {
                log::warn!("{} could not be started: {start_failure}", config.address);
            }
        }
    }

    async fn recover(&mut self, window: &WebviewWindow, config: &ServerConfig) {
        if let Some(until) = self.hold_off_until {
            if Instant::now() < until {
                return;
            }
            self.hold_off_until = None;
        }
        let address = &config.address;
        log::info!("the session for {address} is gone, signing in again");
        let credentials = match session::stored_login(&self.app) {
            Ok(Some(credentials)) => credentials,
            Ok(None) => {
                match server::already_let_in(address).await {
                    Ok(Some(session)) => self.restore(window, address, &session).await,
                    Ok(None) => self.hand_back_to_the_wizard(
                        window,
                        &format!("there is no stored login for {address} any more"),
                    ),
                    Err(problem) => {
                        if !self.failing_login {
                            log::warn!("{address} was not asked to let us in again: {problem}");
                        }
                        self.failing_login = true;
                    }
                }
                return;
            }
            Err(problem) => {
                log::warn!("the stored login for {address} could not be read: {problem}");
                return;
            }
        };
        let outcome = server::login(address, &credentials).await;
        let was_failing = self.failing_login;
        self.failing_login = false;
        match outcome {
            Ok(session) => self.restore(window, address, &session).await,
            Err(AppError::InvalidCredentials) => self.hand_back_to_the_wizard(
                window,
                &format!("the stored login for {address} was rejected"),
            ),
            Err(AppError::RateLimited {
                retry_after_seconds,
            }) => {
                let wait = retry_after_seconds.map_or(RATE_LIMIT_BACKOFF, Duration::from_secs);
                log::info!(
                    "{address} is refusing logins for now, waiting {}s before trying again",
                    wait.as_secs()
                );
                self.hold_off_until = Some(Instant::now() + wait);
            }
            Err(problem) => {
                self.failing_login = true;
                if !was_failing {
                    log::warn!("signing in again to {address} failed: {problem}");
                }
            }
        }
    }

    fn hand_back_to_the_wizard(&self, window: &WebviewWindow, why: &str) {
        disarm(&self.app);
        let showing = window.url().ok();
        if showing_wizard_page(self.watcher.wizard_page.as_ref(), showing.as_ref()) {
            log::info!("{why}, but the wizard is open, so it is left alone");
            return;
        }
        log::info!("{why}, so the wizard will ask for it again");
        let Some(page) = &self.watcher.wizard_page else {
            log::warn!("the app's own page is not known, so the wizard cannot be reopened");
            return;
        };
        if let Err(problem) = window.navigate(page.clone()) {
            log::warn!("the wizard could not be reopened: {problem}");
        }
    }

    async fn restore(
        &self,
        window: &WebviewWindow,
        address: &ServerAddress,
        session: &SessionCookie,
    ) {
        let wizard = self.watcher.wizard_page.clone();
        let saved = address.clone();
        let handed = session::hand_over_session(window, address, session, move |window| {
            back_on_the_server(window, &saved, wizard.as_ref());
            Ok(())
        })
        .await;
        if let Err(problem) = handed {
            log::warn!(
                "the new session for {address} could not be handed to the window: {problem}"
            );
        }
    }
}

fn showing_wizard_page(wizard: Option<&Url>, page: Option<&Url>) -> bool {
    let Some(wizard) = wizard else {
        return false;
    };
    page.is_some_and(|page| windows::shows_wizard_page(page, wizard))
}

async fn show_version_notice(
    app: &AppHandle,
    window: &WebviewWindow,
    address: &ServerAddress,
) -> bool {
    if !window.url().is_ok_and(|url| is_served_by(&url, address)) {
        return false;
    }
    if !session::versions_mismatch(app, address).await {
        return false;
    }
    if let Err(problem) = windows::show_version_mismatch(window) {
        log::warn!("the version notice could not be shown: {problem}");
    }
    true
}

fn back_on_the_server(window: &WebviewWindow, address: &ServerAddress, wizard: Option<&Url>) {
    let showing = window.url().ok();
    if showing_wizard_page(wizard, showing.as_ref()) {
        log::info!("{address} was signed in again, but the wizard stays open");
        return;
    }
    let back = match showing {
        Some(url) if is_served_by(&url, address) && !is_login_page(&url) => window.reload(),
        _ => match address.base_url() {
            Ok(root) => {
                session::allow_server_device_features(window.app_handle(), &root);
                window.navigate(root)
            }
            Err(problem) => {
                log::warn!("the window could not be put back on {address}: {problem}");
                return;
            }
        },
    };
    match back {
        Ok(()) => log::info!("session restored for {address}"),
        Err(problem) => log::warn!("the window could not be put back on {address}: {problem}"),
    }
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

fn is_login_page(url: &Url) -> bool {
    url.path().starts_with(LOGIN_PATH)
}
