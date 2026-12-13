use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::time::sleep;

use crate::config::{self, Credentials, Mode, ServerAddress, ServerConfig};
use crate::discovery::{self, DiscoveredServer};
use crate::error::{AppError, AppResult};
use crate::server::{self, ServerStatus};
use crate::session;
use crate::watcher;

const UPDATE_POLL_INTERVAL: Duration = Duration::from_secs(3);

const UPDATE_ATTEMPTS: u32 = 200;

#[cfg(desktop)]
use crate::install::{self, InstallState, Plan};
#[cfg(desktop)]
use tauri::State;

#[derive(Debug, Serialize)]
pub(crate) struct SetupState {
    server: Option<String>,
    local: Option<String>,
    can_install: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct ResolvedServer {
    address: String,
    status: ServerStatus,
}

#[derive(Debug, Serialize)]
pub(crate) struct AutoConnectResult {
    needs_credentials: bool,
    username: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServerUpdateStatus {
    server: String,
    minimum: String,
    below_minimum: bool,
    can_update: bool,
    address: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct UpdateStarted {
    started: bool,
}

#[tauri::command]
pub(crate) async fn get_setup_state(app: AppHandle) -> AppResult<SetupState> {
    let server = config::read(&app)?.map(|config| config.address.to_string());
    match &server {
        Some(address) => log::info!("setup state: configured for {address}"),
        None => log::info!("setup state: not configured"),
    }
    Ok(SetupState {
        server,
        local: install_address(),
        can_install: cfg!(desktop),
    })
}

#[cfg(desktop)]
fn install_address() -> Option<String> {
    Plan::for_this_mac().map(|plan| plan.address.to_string())
}

#[cfg(mobile)]
fn install_address() -> Option<String> {
    None
}

#[cfg(desktop)]
async fn mode_when_saving(address: &ServerAddress) -> Mode {
    install::mode_when_saving(address).await
}

#[cfg(mobile)]
async fn mode_when_saving(_address: &ServerAddress) -> Mode {
    Mode::Remote
}

#[tauri::command]
pub(crate) async fn discover_servers() -> AppResult<Vec<DiscoveredServer>> {
    let servers = discovery::discover().await;
    if servers.is_empty() {
        log::info!("network search: no Chalie answered");
    } else {
        log::info!("network search: {servers:?}");
    }
    Ok(servers)
}

#[tauri::command]
pub(crate) async fn resolve_server(input: String) -> AppResult<ResolvedServer> {
    let result = server::resolve(&input).await;
    match &result {
        Ok((address, status)) => log::info!(
            "resolve {input}: answered at {address}, has_master_account={}, vault {:?}",
            status.has_master_account,
            status.vault_state
        ),
        Err(e) => log::info!("resolve {input}: {e}"),
    }
    result.map(|(address, status)| ResolvedServer {
        address: address.to_string(),
        status,
    })
}

#[tauri::command]
pub(crate) async fn connect(
    window: WebviewWindow,
    address: String,
    username: String,
    password: String,
) -> AppResult<()> {
    let address = ServerAddress::parse(&address)?;
    let mode = mode_when_saving(&address).await;
    let credentials = Credentials { username, password };
    session::connect_and_show(&window, &address, mode, &credentials).await
}

#[tauri::command]
pub(crate) async fn enter_without_credentials(
    window: WebviewWindow,
    address: String,
) -> AppResult<bool> {
    let address = ServerAddress::parse(&address)?;
    let mode = mode_when_saving(&address).await;
    session::enter_without_credentials(&window, &address, mode).await
}

#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn install_local(
    window: WebviewWindow,
    state: State<'_, InstallState>,
    username: String,
    password: String,
) -> AppResult<()> {
    let plan = Plan::public_installer()?;
    let credentials = Credentials { username, password };
    watcher::disarm(window.app_handle());
    install::install_and_register(&window, &plan, &state, &credentials).await
}

#[tauri::command]
pub(crate) async fn create_account(
    window: WebviewWindow,
    address: String,
    username: String,
    password: String,
) -> AppResult<()> {
    let address = ServerAddress::parse(&address)?;
    let mode = mode_when_saving(&address).await;
    let credentials = Credentials { username, password };
    let cookie = server::register(&address, &credentials).await?;
    session::show(&window, &address, mode, Some(&credentials), &cookie).await
}

#[tauri::command]
pub(crate) async fn auto_connect(window: WebviewWindow) -> AppResult<AutoConnectResult> {
    let app = window.app_handle();
    let config = saved_server(app)?;
    if enter_held_session(&window, &config).await {
        return Ok(AutoConnectResult {
            needs_credentials: false,
            username: None,
        });
    }
    log::info!("relaunch: signing in again to {}", config.address);
    #[cfg_attr(mobile, allow(unused_mut))]
    let mut outcome = sign_in_again(&window, &config).await;
    #[cfg(desktop)]
    {
        let plan = Plan::for_this_mac();
        let stopped_local = matches!((&outcome, &plan), (Err(problem), Some(plan))
            if plan.is_stopped_local(&config, problem));
        if let (true, Some(plan)) = (stopped_local, &plan) {
            let state = app.state::<InstallState>();
            watcher::disarm(app);
            log::info!(
                "{} is not answering, and this Mac's own Chalie is installed; starting it",
                config.address
            );
            outcome = match install::start_or_wait(app, plan, &state, &config.address).await {
                Ok(()) => sign_in_again(&window, &config).await,
                Err(problem) => Err(problem),
            };
        }
    }
    match outcome {
        Ok(()) => Ok(AutoConnectResult {
            needs_credentials: false,
            username: None,
        }),
        Err(AppError::InvalidCredentials) => {
            watcher::disarm(app);
            log::info!("{} was not let in with the saved login", config.address);
            Ok(AutoConnectResult {
                needs_credentials: true,
                username: config
                    .credentials
                    .as_ref()
                    .map(|saved| saved.username.clone()),
            })
        }
        Err(other) => {
            watcher::arm(app, &config.address);
            Err(other)
        }
    }
}

#[tauri::command]
pub(crate) async fn server_update_status(app: AppHandle) -> AppResult<ServerUpdateStatus> {
    let config = saved_server(&app)?;
    let server = server::version(&config.address).await?;
    let minimum = session::MIN_SERVER_VERSION;
    let below_minimum = server::is_below(&server, minimum);
    let can_update = below_minimum && latest_release_meets(minimum).await;
    log::info!(
        "server update status: {} is {server}, this app needs {minimum}, update offered: {can_update}",
        config.address
    );
    Ok(ServerUpdateStatus {
        server,
        minimum: minimum.to_string(),
        below_minimum,
        can_update,
        address: config.address.to_string(),
    })
}

async fn latest_release_meets(minimum: &str) -> bool {
    match server::latest_release().await {
        Ok(latest) => {
            let meets = !server::is_below(&latest, minimum);
            log::info!("the latest Chalie release is {latest}, meets {minimum}: {meets}");
            meets
        }
        Err(problem) => {
            log::info!(
                "the latest Chalie release could not be read, so no update is offered: {problem}"
            );
            false
        }
    }
}

#[tauri::command]
pub(crate) async fn update_server(window: WebviewWindow) -> AppResult<UpdateStarted> {
    let config = saved_server(window.app_handle())?;
    let address = &config.address;
    let session = watcher::held_session(&window, address).await;
    let before = server::version(address).await?;
    if !server::update(address, session.as_ref()).await? {
        log::info!("{address} cannot update itself");
        return Ok(UpdateStarted { started: false });
    }
    log::info!("{address} started updating from {before}");
    wait_for_update(address, &before).await;
    Ok(UpdateStarted { started: true })
}

#[tauri::command]
pub(crate) async fn open_server(window: WebviewWindow) -> AppResult<()> {
    let app = window.app_handle();
    let config = saved_server(app)?;
    watcher::arm(app, &config.address);
    session::navigate_to_server(&window, &config.address)
}

fn saved_server(app: &AppHandle) -> AppResult<ServerConfig> {
    config::read(app)?.ok_or_else(|| AppError::Config {
        message: "no server has been configured yet".to_string(),
    })
}

async fn wait_for_update(address: &ServerAddress, before: &str) {
    let mut silent = false;
    for _ in 0..UPDATE_ATTEMPTS {
        sleep(UPDATE_POLL_INTERVAL).await;
        match server::version(address).await {
            Ok(version) if server::versions_differ(before, &version) => {
                log::info!("{address} came back as version {version}");
                return;
            }
            Ok(_) => silent = false,
            Err(problem) => {
                if !silent {
                    log::info!("{address} is not answering while it updates: {problem}");
                }
                silent = true;
            }
        }
    }
    log::warn!("{address} never came back on a different version");
}

async fn enter_held_session(window: &WebviewWindow, config: &ServerConfig) -> bool {
    let address = &config.address;
    let Some(session) = watcher::held_session(window, address).await else {
        return false;
    };
    let status = match server::status_with_session(address, Some(&session)).await {
        Ok(status) => status,
        Err(problem) => {
            log::info!("relaunch: the session the window holds was refused: {problem}");
            return false;
        }
    };
    if !status.has_session {
        return false;
    }
    if let Err(problem) = session::enter(window, address).await {
        log::warn!("relaunch: the window could not be shown {address}: {problem}");
        return false;
    }
    watcher::arm(window.app_handle(), address);
    log::info!("relaunch: the window is still signed in to {address}");
    true
}

async fn sign_in_again(window: &WebviewWindow, config: &ServerConfig) -> AppResult<()> {
    match &config.credentials {
        Some(credentials) => {
            session::connect_and_show(window, &config.address, config.mode, credentials).await
        }
        None => {
            match session::enter_without_credentials(window, &config.address, config.mode).await? {
                true => Ok(()),
                false => Err(AppError::InvalidCredentials),
            }
        }
    }
}
