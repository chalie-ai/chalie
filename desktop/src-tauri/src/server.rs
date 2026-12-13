use std::fmt;
use std::time::Duration;

use reqwest::header::{COOKIE, RETRY_AFTER, SET_COOKIE, USER_AGENT};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tauri::webview::Cookie;
use tauri::Url;

use crate::config::{Credentials, ServerAddress};
use crate::error::{AppError, AppResult};

pub(crate) const SESSION_COOKIE_NAME: &str = "chalie_session";

const HEALTH_PATH: &str = "health";
#[cfg(desktop)]
const READY_PATH: &str = "ready";
const STATUS_PATH: &str = "api/auth/status";
const LOGIN_PATH: &str = "api/auth/login";
const REGISTER_PATH: &str = "api/auth/register";
const LET_IN_PATH: &str = "api/threads/all?limit=1";
const UPDATE_PATH: &str = "api/system/update";
const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/chalie-ai/chalie/releases/latest";
const RELEASE_USER_AGENT: &str = "Chalie-app";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const PROBE_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum VaultState {
    Unlocked,
    Locked,
    Uninitialized,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ServerStatus {
    pub(crate) has_master_account: bool,
    pub(crate) vault_state: VaultState,
    pub(crate) has_session: bool,
}

#[derive(Clone)]
pub(crate) struct SessionCookie(Cookie<'static>);

impl SessionCookie {
    pub(crate) fn cookie(&self) -> &Cookie<'static> {
        &self.0
    }

    pub(crate) fn from_cookie(cookie: Cookie<'static>) -> Self {
        Self(cookie)
    }
}

impl fmt::Debug for SessionCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionCookie(<redacted>)")
    }
}

#[derive(Debug, Deserialize)]
struct Health {
    version: String,
}

async fn health(client: &reqwest::Client, address: &ServerAddress) -> AppResult<Health> {
    let url = endpoint(address, HEALTH_PATH)?;
    let response = get(client, &url).await?;
    if !response.status().is_success() {
        return Err(not_chalie(&url, response.status()));
    }
    response
        .json::<Health>()
        .await
        .map_err(|e| AppError::NotChalie {
            message: format!("{url} did not return Chalie's version: {e}"),
        })
}

pub(crate) async fn version(address: &ServerAddress) -> AppResult<String> {
    Ok(health(&client(None)?, address).await?.version)
}

pub(crate) fn versions_differ(before: &str, after: &str) -> bool {
    core(before) != core(after)
}

pub(crate) fn is_below(version: &str, minimum: &str) -> bool {
    let (Some(version), Some(minimum)) = (numbers(version), numbers(minimum)) else {
        return false;
    };
    let places = version.len().max(minimum.len());
    padded(&version, places) < padded(&minimum, places)
}

pub(crate) async fn latest_release() -> AppResult<String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }

    let url = Url::parse(LATEST_RELEASE_URL).map_err(|e| AppError::InvalidAddress {
        message: format!("{LATEST_RELEASE_URL}: {e}"),
    })?;
    let response = client(None)?
        .get(url.clone())
        .header(USER_AGENT, RELEASE_USER_AGENT)
        .send()
        .await
        .map_err(|e| send_failed(&url, &e))?;
    if !response.status().is_success() {
        return Err(not_chalie(&url, response.status()));
    }
    let release = response
        .json::<Release>()
        .await
        .map_err(|e| AppError::NotChalie {
            message: format!("{url} did not name the latest release: {e}"),
        })?;
    Ok(release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name)
        .to_string())
}

fn core(version: &str) -> &str {
    version.split('-').next().unwrap_or(version)
}

fn numbers(version: &str) -> Option<Vec<u64>> {
    core(version.trim())
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}

fn padded(parts: &[u64], places: usize) -> Vec<u64> {
    let mut padded = parts.to_vec();
    padded.resize(places, 0);
    padded
}

#[cfg(desktop)]
pub(crate) async fn is_ready(address: &ServerAddress) -> bool {
    let url = match endpoint(address, READY_PATH) {
        Ok(url) => url,
        Err(problem) => {
            log::warn!("{address} cannot be asked whether it is ready: {problem}");
            return false;
        }
    };
    let Ok(client) = client(None) else {
        return false;
    };
    matches!(get(&client, &url).await, Ok(response) if response.status().is_success())
}

pub(crate) async fn probe(address: &ServerAddress) -> AppResult<ServerStatus> {
    let prober = client(Some(PROBE_CONNECT_TIMEOUT))?;
    health(&prober, address).await?;
    asking(&prober, address, None).await
}

pub(crate) async fn resolve(input: &str) -> AppResult<(ServerAddress, ServerStatus)> {
    let mut answers = Vec::new();
    for address in ServerAddress::candidates(input)? {
        match probe(&address).await {
            Ok(status) => return Ok((address, status)),
            Err(problem) => answers.push(format!("{address}: {problem}")),
        }
    }
    Err(AppError::Unreachable {
        message: format!("no Chalie answered at {}", answers.join(", ")),
    })
}

pub(crate) async fn status_with_session(
    address: &ServerAddress,
    session: Option<&SessionCookie>,
) -> AppResult<ServerStatus> {
    asking(&client(None)?, address, session).await
}

async fn asking(
    client: &reqwest::Client,
    address: &ServerAddress,
    session: Option<&SessionCookie>,
) -> AppResult<ServerStatus> {
    let url = endpoint(address, STATUS_PATH)?;
    let mut request = client.get(url.clone());
    if let Some(session) = session {
        request = request.header(COOKIE, session_header(session));
    }
    let response = request.send().await.map_err(|e| send_failed(&url, &e))?;
    if !response.status().is_success() {
        return Err(not_chalie(&url, response.status()));
    }
    response
        .json::<ServerStatus>()
        .await
        .map_err(|e| AppError::NotChalie {
            message: format!("{url} did not return Chalie's auth status: {e}"),
        })
}

pub(crate) async fn login(
    address: &ServerAddress,
    credentials: &Credentials,
) -> AppResult<SessionCookie> {
    let url = endpoint(address, LOGIN_PATH)?;
    let response = client(None)?
        .post(url.clone())
        .json(credentials)
        .send()
        .await
        .map_err(|e| send_failed(&url, &e))?;
    let status = response.status();
    log::info!("login {url} answered {}", status.as_u16());
    match status {
        StatusCode::OK => session_cookie(&response),
        StatusCode::UNAUTHORIZED => Err(AppError::InvalidCredentials),
        StatusCode::TOO_MANY_REQUESTS => Err(AppError::RateLimited {
            retry_after_seconds: retry_after_seconds(&response),
        }),
        other => Err(AppError::ServerFailed {
            status: other.as_u16(),
        }),
    }
}

pub(crate) async fn already_let_in(address: &ServerAddress) -> AppResult<Option<SessionCookie>> {
    let url = endpoint(address, LET_IN_PATH)?;
    let response = get(&client(None)?, &url).await?;
    let status = response.status();
    if !status.is_success() {
        log::info!("{url} answered {} without letting us in", status.as_u16());
        return Ok(None);
    }
    match session_cookie(&response) {
        Ok(session) => {
            log::info!("{address} let us in without a login");
            Ok(Some(session))
        }
        Err(problem) => {
            log::info!("{url} answered {} but {problem}", status.as_u16());
            Ok(None)
        }
    }
}

pub(crate) async fn register(
    address: &ServerAddress,
    credentials: &Credentials,
) -> AppResult<SessionCookie> {
    let url = endpoint(address, REGISTER_PATH)?;
    let response = client(None)?
        .post(url.clone())
        .json(credentials)
        .send()
        .await
        .map_err(|e| send_failed(&url, &e))?;
    let status = response.status();
    log::info!("register {url} answered {}", status.as_u16());
    match status {
        StatusCode::CREATED => session_cookie(&response),
        StatusCode::CONFLICT => Err(AppError::AccountExists),
        StatusCode::UNPROCESSABLE_ENTITY => Err(AppError::InvalidAccount {
            message: refusal(response).await,
        }),
        other => Err(AppError::ServerFailed {
            status: other.as_u16(),
        }),
    }
}

pub(crate) async fn update(
    address: &ServerAddress,
    session: Option<&SessionCookie>,
) -> AppResult<bool> {
    let url = endpoint(address, UPDATE_PATH)?;
    let mut request = client(None)?.post(url.clone());
    if let Some(session) = session {
        request = request.header(COOKIE, session_header(session));
    }
    let response = request.send().await.map_err(|e| send_failed(&url, &e))?;
    let status = response.status();
    log::info!("update {url} answered {}", status.as_u16());
    match status {
        StatusCode::ACCEPTED => Ok(true),
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED | StatusCode::CONFLICT => Ok(false),
        other => Err(AppError::ServerFailed {
            status: other.as_u16(),
        }),
    }
}

async fn refusal(response: reqwest::Response) -> String {
    #[derive(Deserialize)]
    struct Refused {
        error: String,
        #[serde(default)]
        details: Vec<Reason>,
    }
    #[derive(Deserialize)]
    struct Reason {
        msg: String,
    }

    let Ok(refused) = response.json::<Refused>().await else {
        return "the server did not say what was wrong with them".to_string();
    };
    if refused.details.is_empty() {
        return refused.error;
    }
    refused
        .details
        .into_iter()
        .map(|reason| reason.msg)
        .collect::<Vec<_>>()
        .join("; ")
}

fn session_header(session: &SessionCookie) -> String {
    let cookie = session.cookie();
    format!("{}={}", cookie.name(), cookie.value())
}

fn endpoint(address: &ServerAddress, path: &str) -> AppResult<Url> {
    address
        .base_url()?
        .join(path)
        .map_err(|e| AppError::InvalidAddress {
            message: format!("{address}/{path}: {e}"),
        })
}

async fn get(client: &reqwest::Client, url: &Url) -> AppResult<reqwest::Response> {
    client
        .get(url.clone())
        .send()
        .await
        .map_err(|e| send_failed(url, &e))
}

fn client(connect_timeout: Option<Duration>) -> AppResult<reqwest::Client> {
    let mut builder = reqwest::Client::builder().timeout(REQUEST_TIMEOUT);
    if let Some(timeout) = connect_timeout {
        builder = builder.connect_timeout(timeout);
    }
    builder.build().map_err(no_client)
}

fn no_client(problem: reqwest::Error) -> AppError {
    AppError::Config {
        message: format!("no HTTP client: {problem}"),
    }
}

fn session_cookie(response: &reqwest::Response) -> AppResult<SessionCookie> {
    for header in response.headers().get_all(SET_COOKIE) {
        let Ok(text) = header.to_str() else { continue };
        let Ok(cookie) = Cookie::parse(text) else {
            continue;
        };
        if cookie.name() == SESSION_COOKIE_NAME {
            return Ok(SessionCookie(cookie.into_owned()));
        }
    }
    Err(AppError::NotChalie {
        message: format!("the login succeeded but set no {SESSION_COOKIE_NAME} cookie"),
    })
}

fn retry_after_seconds(response: &reqwest::Response) -> Option<u64> {
    response
        .headers()
        .get(RETRY_AFTER)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

fn send_failed(url: &Url, error: &reqwest::Error) -> AppError {
    let message = format!("{url}: {error}");
    if error.is_connect() || error.is_timeout() {
        AppError::Unreachable { message }
    } else {
        AppError::NotChalie { message }
    }
}

fn not_chalie(url: &Url, status: StatusCode) -> AppError {
    AppError::NotChalie {
        message: format!("{url} answered {}", status.as_u16()),
    }
}
