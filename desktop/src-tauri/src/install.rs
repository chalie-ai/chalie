use std::fs;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::time::sleep;

use crate::config::{Credentials, Mode, ServerAddress, ServerConfig};
use crate::error::{AppError, AppResult};
use crate::server;
use crate::session;

const PUBLIC_INSTALLER: &str = "curl -fsSL https://chalie.ai/install | bash";

const DEFAULT_LOGIN_SHELL: &str = "/bin/zsh";

const CHALIE_APP: &str = ".chalie/app";
const CHALIE_COMMAND: &str = ".local/bin/chalie";
const CHALIE_LOG: &str = ".chalie/chalie.log";
const CHALIE_PID_FILE: &str = ".chalie/chalie.pid";

const LSOF: &str = "lsof";

const READY_WITHIN: Duration = Duration::from_secs(8 * 60);
const READY_POLL: Duration = Duration::from_secs(3);

const OUTPUT_EVENT: &str = "install-output";
const PHASE_EVENT: &str = "install-phase";

#[derive(Debug, Clone)]
pub(crate) struct Plan {
    home: PathBuf,
    login_shell: PathBuf,
    pub(crate) address: ServerAddress,
    chalie_log: PathBuf,
}

impl Plan {
    pub(crate) fn public_installer() -> AppResult<Self> {
        let Some(home) = std::env::var_os("HOME") else {
            return Err(AppError::Config {
                message: "there is no HOME in this app's environment, so the installer cannot \
                          be told where to install"
                    .to_string(),
            });
        };
        let home = PathBuf::from(home);
        Ok(Self {
            login_shell: std::env::var_os("SHELL")
                .map(PathBuf::from)
                .filter(|shell| shell.is_absolute())
                .unwrap_or_else(|| PathBuf::from(DEFAULT_LOGIN_SHELL)),
            address: ServerAddress::local()?,
            chalie_log: home.join(CHALIE_LOG),
            home,
        })
    }

    pub(crate) fn for_this_mac() -> Option<Self> {
        Self::public_installer()
            .inspect_err(|problem| log::warn!("this Mac's own Chalie cannot be started: {problem}"))
            .ok()
    }

    pub(crate) fn installed(&self) -> bool {
        self.home.join(CHALIE_APP).is_dir() && self.home.join(CHALIE_COMMAND).exists()
    }

    pub(crate) fn is_stopped_local(&self, config: &ServerConfig, problem: &AppError) -> bool {
        matches!(problem, AppError::Unreachable { .. })
            && config.mode == Mode::Local
            && self.installed()
    }

    pub(crate) fn running_pid(&self) -> Option<u32> {
        let said = fs::read_to_string(self.home.join(CHALIE_PID_FILE)).ok()?;
        let pid: u32 = said.trim().parse().ok()?;
        (pid > 0 && answering(pid)).then_some(pid)
    }

    pub(crate) async fn answers_at(&self, address: &ServerAddress) -> bool {
        let Some(pid) = self.running_pid() else {
            return false;
        };
        listening_pids(address.port()).await.contains(&pid)
    }
}

pub(crate) async fn mode_when_saving(address: &ServerAddress) -> Mode {
    let this_install = Mode::for_host(address.host()) == Mode::Local
        && match Plan::public_installer() {
            Ok(plan) => plan.answers_at(address).await,
            Err(_) => false,
        };
    match this_install {
        true => Mode::Local,
        false => Mode::Remote,
    }
}

async fn listening_pids(port: u16) -> Vec<u32> {
    let Ok(ended) = Command::new(LSOF)
        .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-t"])
        .output()
        .await
    else {
        log::warn!("{LSOF} could not be run, so no Chalie here is recognised as installed");
        return Vec::new();
    };
    if !ended.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&ended.stdout)
        .lines()
        .filter_map(|said| said.trim().parse::<u32>().ok())
        .collect()
}

fn answering(pid: u32) -> bool {
    match unsafe { libc::kill(pid as libc::pid_t, 0) } {
        0 => true,
        _ => std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM),
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Installing,
    Starting,
    Waiting,
    CreatingAccount,
    Connecting,
}

#[derive(Default)]
pub(crate) struct InstallState {
    running: Mutex<bool>,
}

impl InstallState {
    fn claim(&self) -> AppResult<Slot<'_>> {
        let mut running = self.running();
        if *running {
            return Err(AppError::InstallRunning);
        }
        *running = true;
        Ok(Slot(self))
    }

    fn running(&self) -> MutexGuard<'_, bool> {
        self.running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

struct Slot<'a>(&'a InstallState);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.running() = false;
    }
}

pub(crate) async fn install_and_register(
    window: &WebviewWindow,
    plan: &Plan,
    state: &InstallState,
    credentials: &Credentials,
) -> AppResult<()> {
    let app = window.app_handle();
    let _slot = state.claim()?;
    if plan.installed() {
        log::info!("Chalie is already installed here, so nothing is installed again");
    } else {
        announce(app, Phase::Installing);
        let ended = run(plan, PUBLIC_INSTALLER, true, |line| report(app, line)).await?;
        if !ended.success() {
            return Err(AppError::InstallFailed {
                message: format!(
                    "the installer ended with {ended}. Everything it printed is in {}.",
                    app_log_path(app)
                ),
            });
        }
    }
    start_then_wait(
        plan,
        &plan.address,
        |phase| announce(app, phase),
        |line| report(app, line),
    )
    .await?;
    announce(app, Phase::CreatingAccount);
    let session = server::register(&plan.address, credentials).await?;
    announce(app, Phase::Connecting);
    session::show(
        window,
        &plan.address,
        Mode::Local,
        Some(credentials),
        &session,
    )
    .await
}

pub(crate) async fn start_installed_chalie(
    app: &AppHandle,
    plan: &Plan,
    state: &InstallState,
    shown: bool,
    wait_at: &ServerAddress,
) -> AppResult<()> {
    let _slot = state.claim()?;
    let on_phase = |phase| match shown {
        true => announce(app, phase),
        false => log::info!("background start: {phase:?}"),
    };
    let on_output = |line: &str| match shown {
        true => report(app, line),
        false => log::info!(target: "installer", "{line}"),
    };
    start_then_wait(plan, wait_at, on_phase, on_output).await
}

pub(crate) async fn start_or_wait(
    app: &AppHandle,
    plan: &Plan,
    state: &InstallState,
    wait_at: &ServerAddress,
) -> AppResult<()> {
    match start_installed_chalie(app, plan, state, true, wait_at).await {
        Err(AppError::InstallRunning) => {
            log::info!("{wait_at} is already being started; waiting for it");
            announce(app, Phase::Waiting);
            wait_until_ready(plan, wait_at, None).await
        }
        outcome => outcome,
    }
}

async fn start_then_wait(
    plan: &Plan,
    wait_at: &ServerAddress,
    on_phase: impl Fn(Phase),
    on_output: impl Fn(&str),
) -> AppResult<()> {
    if let Some(pid) = plan.running_pid() {
        if !listening_pids(wait_at.port()).await.contains(&pid) {
            log::info!("this Mac's own Chalie (pid {pid}) is running, but not at {wait_at}");
            return Err(AppError::AlreadyRunning);
        }
        log::info!("this Mac's own Chalie (pid {pid}) already answers at {wait_at}");
        on_phase(Phase::Waiting);
        return wait_until_ready(plan, wait_at, None).await;
    }
    on_phase(Phase::Starting);
    let start = format!(
        "{}/{CHALIE_COMMAND} start --port={}",
        plan.home.display(),
        wait_at.port()
    );
    let ended = run(plan, &start, false, &on_output).await?;
    let gave_up = (!ended.success()).then_some(ended);
    if gave_up.is_some() {
        let line =
            format!("the command that starts Chalie ended with {ended}; waiting for it anyway");
        log::warn!("{line}");
        on_output(&line);
    }
    on_phase(Phase::Waiting);
    wait_until_ready(plan, wait_at, gave_up).await
}

async fn run(
    plan: &Plan,
    command: &str,
    kill_on_drop: bool,
    report: impl Fn(&str),
) -> AppResult<ExitStatus> {
    let shell = plan.login_shell.display().to_string();
    let mut child = Command::new(&plan.login_shell)
        .args(["-i", "-l", "-c", &format!("exec 2>&1\n{command}")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .process_group(0)
        .kill_on_drop(kill_on_drop)
        .spawn()
        .map_err(|problem| AppError::InstallFailed {
            message: format!("{shell} could not be started: {problem}"),
        })?;
    if let Some(output) = child.stdout.take() {
        let mut lines = BufReader::new(output).lines();
        loop {
            match lines.next_line().await {
                Ok(None) => break,
                Ok(Some(line)) => report(&line),
                Err(problem) => {
                    report(&format!(
                        "(this output could not be read any further: {problem})"
                    ));
                    break;
                }
            }
        }
    }
    child
        .wait()
        .await
        .map_err(|problem| AppError::InstallFailed {
            message: format!("{shell} could not be waited for: {problem}"),
        })
}

async fn wait_until_ready(
    plan: &Plan,
    wait_at: &ServerAddress,
    start_gave_up: Option<ExitStatus>,
) -> AppResult<()> {
    let deadline = Instant::now() + READY_WITHIN;
    loop {
        if server::is_ready(wait_at).await {
            log::info!("{wait_at} is ready");
            return Ok(());
        }
        if Instant::now() >= deadline {
            let start = match start_gave_up {
                Some(status) => format!(" The command that starts it ended with {status}."),
                None => String::new(),
            };
            return Err(AppError::NotReady {
                message: format!(
                    "Chalie did not answer at {wait_at} within {} seconds.{start} Its own log is at {}.",
                    READY_WITHIN.as_secs(),
                    plan.chalie_log.display()
                ),
            });
        }
        sleep(READY_POLL).await;
    }
}

fn announce(app: &AppHandle, phase: Phase) {
    log::info!("install: {phase:?}");
    if let Err(problem) = app.emit(PHASE_EVENT, phase) {
        log::warn!("the wizard could not be told the install reached {phase:?}: {problem}");
    }
}

fn report(app: &AppHandle, line: &str) {
    log::info!(target: "installer", "{line}");
    if let Err(problem) = app.emit(OUTPUT_EVENT, line) {
        log::warn!("the installer's output could not be shown in the window: {problem}");
    }
}

fn app_log_path(app: &AppHandle) -> String {
    match app.path().app_log_dir() {
        Ok(dir) => dir
            .join(&app.package_info().name)
            .with_extension("log")
            .display()
            .to_string(),
        Err(problem) => format!("this app's log folder, which could not be located: {problem}"),
    }
}
