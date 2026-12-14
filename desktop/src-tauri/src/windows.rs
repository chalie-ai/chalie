use tauri::utils::config::{FrontendDist, WebviewUrl, WindowConfig};
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Manager, Url, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry};
use tauri_plugin_opener::OpenerExt;

#[cfg(desktop)]
use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

use crate::config::{self, ServerAddress};
use crate::error::{AppError, AppResult};
use crate::session;
use crate::watcher::{self, MAIN_WINDOW};

#[cfg(desktop)]
const RELOAD: &str = "reload";

const CHANGE_SERVER: &str = "change-server";

const SERVER_UPDATE: &str = "server-update";

const WIZARD_FLAGS: [&str; 2] = [CHANGE_SERVER, SERVER_UPDATE];

#[cfg(desktop)]
const CHANGE_SERVER_MENU: &str = "change-server-menu";

const APP_PAGE: &str = "tauri://localhost";

const PLATFORM: &str = if cfg!(target_os = "ios") {
    "ios"
} else {
    "macos"
};

fn os_major_version() -> Option<u32> {
    let key = b"kern.osproductversion\0";
    let mut length: libc::size_t = 0;
    let status = unsafe {
        libc::sysctlbyname(
            key.as_ptr().cast(),
            std::ptr::null_mut(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || length == 0 {
        return None;
    }
    let mut buffer = vec![0u8; length];
    let status = unsafe {
        libc::sysctlbyname(
            key.as_ptr().cast(),
            buffer.as_mut_ptr().cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 {
        return None;
    }
    let version = std::str::from_utf8(&buffer).ok()?.trim_end_matches('\0');
    version.split('.').next()?.parse().ok()
}

fn features() -> Vec<&'static str> {
    let mut features: Vec<&'static str> = Vec::new();
    if os_major_version().is_some_and(|major| major >= 26) {
        features.push("dictation");
    }
    features.push("location");
    features
}

#[derive(Debug)]
enum Verdict {
    Server,
    App,
    External,
    Refused,
}

fn classify(
    url: &Url,
    server: Option<&ServerAddress>,
    wizard: Option<&Url>,
    dev: Option<&Url>,
) -> Verdict {
    if server.is_some_and(|address| watcher::is_served_by(url, address)) {
        return Verdict::Server;
    }
    if url.as_str() == "about:blank"
        || wizard.is_some_and(|page| is_wizard_page(url, page))
        || dev.is_some_and(|dev| dev.origin() == url.origin())
    {
        return Verdict::App;
    }
    match url.scheme() {
        "http" | "https" | "mailto" | "tel" => Verdict::External,
        _ => Verdict::Refused,
    }
}

fn is_wizard_page(url: &Url, wizard: &Url) -> bool {
    url == wizard || shows_wizard_page(url, wizard)
}

pub(crate) fn shows_wizard_page(url: &Url, wizard: &Url) -> bool {
    same_page(url, wizard)
        && url
            .query()
            .is_some_and(|query| WIZARD_FLAGS.iter().any(|flag| has_flag(query, flag)))
}

fn has_flag(query: &str, flag: &str) -> bool {
    query.split('&').any(|part| part == flag)
}

fn same_page(url: &Url, wizard: &Url) -> bool {
    url.scheme() == wizard.scheme()
        && url.host_str() == wizard.host_str()
        && url.port() == wizard.port()
        && url.path().trim_end_matches('/') == wizard.path().trim_end_matches('/')
}

fn flag_page(wizard: &Url, flag: &str) -> Url {
    let query = match wizard.query() {
        Some(current) if has_flag(current, flag) => current.to_string(),
        Some(current) => format!("{current}&{flag}"),
        None => flag.to_string(),
    };
    let mut page = wizard.clone();
    page.set_query(Some(&query));
    page
}

fn app_flag(wizard: &Url) -> String {
    let flag = serde_json::json!({
        "platform": PLATFORM,
        "features": features(),
        "changeServerUrl": flag_page(wizard, CHANGE_SERVER).to_string(),
    });
    let said = flag.to_string();
    let fields = said.strip_suffix('}').unwrap_or("{}");
    format!(
        "if (!window.chalieApp) {{ Object.defineProperty(window, 'chalieApp', \
         {{ value: Object.freeze({fields}, accessToken: (rejected) => \
         window.__TAURI_INTERNALS__.invoke('access_token', {{ rejected: rejected ?? null }}) }}) }}); }}"
    )
}

fn app_page(app: &AppHandle, page: &WebviewUrl) -> tauri::Result<Url> {
    let configured = if cfg!(dev) {
        app.config().build.dev_url.clone()
    } else {
        match app.config().build.frontend_dist.as_ref() {
            Some(FrontendDist::Url(url)) => Some(url.clone()),
            _ => None,
        }
    };
    let base = match configured {
        Some(url) => url,
        None => Url::parse(APP_PAGE).map_err(tauri::Error::InvalidUrl)?,
    };
    match page {
        WebviewUrl::App(path) if path.as_os_str() != "index.html" => Ok(base
            .join(&path.to_string_lossy())
            .map_err(tauri::Error::InvalidUrl)?),
        WebviewUrl::External(url) | WebviewUrl::CustomProtocol(url) => Ok(url.clone()),
        _ => Ok(base),
    }
}

fn verdict(app: &AppHandle, url: &Url) -> Verdict {
    let dev = if cfg!(dev) {
        app.config().build.dev_url.as_ref()
    } else {
        None
    };
    let wizard = watcher::wizard_page(app);
    classify(url, saved_address(app).as_ref(), wizard.as_ref(), dev)
}

fn saved_address(app: &AppHandle) -> Option<ServerAddress> {
    match config::read(app) {
        Ok(config) => config.map(|config| config.address),
        Err(problem) => {
            log::warn!(
                "the saved configuration cannot be read, so no server page is let in: {problem}"
            );
            None
        }
    }
}

fn download_allowed(url: &Url, server: Option<&ServerAddress>) -> bool {
    let Some(address) = server else {
        return false;
    };
    if url.scheme() == "blob" {
        return Url::parse(url.path()).is_ok_and(|inner| watcher::is_served_by(&inner, address));
    }
    watcher::is_served_by(url, address)
}

fn open_externally(app: &AppHandle, url: &Url) {
    if let Err(problem) = app.opener().open_url(url.as_str(), None::<&str>) {
        log::warn!("the browser was not asked to open {url}: {problem}");
    }
}

fn guarded<'a>(
    app: &AppHandle,
    builder: WebviewWindowBuilder<'a, Wry, AppHandle>,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let navigating = app.clone();
    let opening = app.clone();
    builder
        .on_navigation(move |url| match verdict(&navigating, url) {
            Verdict::Server | Verdict::App => true,
            Verdict::External => {
                open_externally(&navigating, url);
                false
            }
            Verdict::Refused => {
                log::warn!("a page tried to go to {url}, which the app does not open");
                false
            }
        })
        .on_new_window(move |url, _features| new_window(&opening, &url))
        .on_download(|webview, event| match event {
            DownloadEvent::Requested { url, .. } => {
                let allowed = download_allowed(&url, saved_address(webview.app_handle()).as_ref());
                if !allowed {
                    log::warn!("a download from {url} was refused: it is not the server's");
                }
                allowed
            }
            DownloadEvent::Finished { url, success, .. } => {
                log::info!("download from {url} finished, success: {success}");
                true
            }
            _ => false,
        })
}

pub(crate) fn replace_page(window: &WebviewWindow, url: &Url) -> tauri::Result<()> {
    let script = format!(
        "window.location.replace({})",
        serde_json::to_string(url.as_str())?
    );
    window.eval(&script)
}

fn new_window(app: &AppHandle, url: &Url) -> NewWindowResponse<Wry> {
    match verdict(app, url) {
        Verdict::Server => match app.get_webview_window(MAIN_WINDOW) {
            Some(window) => {
                session::allow_server_device_features(app, url);
                if let Err(problem) = replace_page(&window, url) {
                    log::warn!("{url} could not be shown in the {MAIN_WINDOW} window: {problem}");
                }
            }
            None => log::warn!("there is no {MAIN_WINDOW} window to show {url} in"),
        },
        Verdict::External => open_externally(app, url),
        Verdict::App | Verdict::Refused => {
            log::warn!("a page asked for a window on {url}, which the app does not open");
        }
    }
    NewWindowResponse::Deny
}

fn main_config(app: &AppHandle) -> tauri::Result<&WindowConfig> {
    app.config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW)
        .ok_or(tauri::Error::WindowNotFound)
}

fn flag_target(app: &AppHandle, flag: &str) -> tauri::Result<Url> {
    let config = main_config(app)?;
    Ok(flag_page(&app_page(app, &config.url)?, flag))
}

pub(crate) fn open_main(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let config = main_config(app)?;
    let window = guarded(
        app,
        WebviewWindowBuilder::from_config(app, config)?
            .initialization_script(app_flag(&app_page(app, &config.url)?)),
    )
    .build()?;
    watch_returns(app, &window);
    #[cfg(target_os = "ios")]
    crate::keyboard::follow(&window);
    Ok(window)
}

fn watch_returns(app: &AppHandle, window: &WebviewWindow) {
    let watching = app.clone();
    window.on_window_event(move |event| match event {
        #[cfg(mobile)]
        WindowEvent::Resumed => watcher::came_back(&watching),
        #[cfg(desktop)]
        WindowEvent::Focused(true) => watcher::came_back(&watching),
        _ => {}
    });
}

pub(crate) fn show_server_update(window: &WebviewWindow) -> AppResult<()> {
    let page =
        flag_target(window.app_handle(), SERVER_UPDATE).map_err(|problem| AppError::Webview {
            message: format!("the app's own page is not known: {problem}"),
        })?;
    if window.url().ok().as_ref() == Some(&page) {
        return Ok(());
    }
    log::info!("showing the server update notice at {page}");
    replace_page(window, &page).map_err(|problem| AppError::Webview {
        message: format!("the server update notice was not shown: {problem}"),
    })
}

#[cfg(desktop)]
pub(crate) fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    add_change_server(app, &menu)?;
    add_reload(app, &menu)?;
    Ok(menu)
}

#[cfg(desktop)]
fn add_reload(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
    let reload = MenuItem::with_id(app, RELOAD, "Reload", true, Some("CmdOrCtrl+R"))?;
    for item in menu.items()? {
        if let Some(view) = item.as_submenu() {
            if view.text()? == "View" {
                view.append(&reload)?;
                return Ok(());
            }
        }
    }
    log::warn!("the menu has no View menu, so it has no Reload");
    Ok(())
}

#[cfg(desktop)]
fn add_change_server(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
    let Some(host) = app_menu(app, menu)? else {
        log::warn!("the app has no menu at all, so it has no Change Server item");
        return Ok(());
    };
    let change_server = MenuItem::with_id(
        app,
        CHANGE_SERVER_MENU,
        "Change Server…",
        true,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let below_about = below_about(&host)?;
    host.insert(&separator, below_about)?;
    host.insert(&change_server, below_about + 1)
}

#[cfg(desktop)]
fn app_menu(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<Option<Submenu<Wry>>> {
    let name = &app.package_info().name;
    let mut first = None;
    for item in menu.items()? {
        let Some(submenu) = item.as_submenu() else {
            continue;
        };
        if first.is_none() {
            first = Some(submenu.clone());
        }
        if submenu.text()?.eq_ignore_ascii_case(name) {
            return Ok(Some(submenu.clone()));
        }
    }
    Ok(first)
}

#[cfg(desktop)]
fn below_about(host: &Submenu<Wry>) -> tauri::Result<usize> {
    let items = host.items()?;
    for (index, item) in items.iter().enumerate() {
        let Some(predefined) = item.as_predefined_menuitem() else {
            continue;
        };
        if predefined.text()?.to_ascii_lowercase().contains("about") {
            return Ok(index + 1);
        }
    }
    Ok(items.len())
}

#[cfg(desktop)]
pub(crate) fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    if event.id() == CHANGE_SERVER_MENU {
        show_change_server(app);
        return;
    }
    if event.id() != RELOAD {
        return;
    }
    let Some(window) = app
        .webview_windows()
        .into_values()
        .find(|window| window.is_focused().unwrap_or(false))
    else {
        return;
    };
    if let Err(problem) = window.reload() {
        let label = window.label();
        log::warn!("the {label} window could not be reloaded: {problem}");
    }
}

#[cfg(desktop)]
fn show_change_server(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        log::warn!("there is no {MAIN_WINDOW} window to open the change-server wizard in");
        return;
    };
    let Ok(page) = flag_target(app, CHANGE_SERVER) else {
        log::warn!("the app's own page is not known, so the change-server wizard cannot be opened");
        return;
    };
    if window.url().ok().as_ref() == Some(&page) {
        return;
    }
    if let Err(problem) = replace_page(&window, &page) {
        log::warn!("the change-server wizard could not be opened: {problem}");
    }
}
