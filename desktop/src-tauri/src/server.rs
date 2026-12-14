use std::time::Duration;

use reqwest::header::{AUTHORIZATION, USER_AGENT};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tauri::Url;

use crate::config::ServerAddress;
use crate::error::{AppError, AppResult};

const HEALTH_PATH: &str = "health";
#[cfg(desktop)]
const READY_PATH: &str = "ready";
const STATUS_PATH: &str = "api/auth/status";
const LOGIN_PATH: &str = "login/";
const TOKEN_PATH: &str = "api/auth/token";
const UPDATE_PATH: &str = "api/system/update";
pub(crate) const CALLBACK_SCHEME: &str = "chalie";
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
    asking(&prober, address).await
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

async fn asking(client: &reqwest::Client, address: &ServerAddress) -> AppResult<ServerStatus> {
    let url = endpoint(address, STATUS_PATH)?;
    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|e| send_failed(&url, &e))?;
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

pub(crate) fn sign_in_url(
    address: &ServerAddress,
    state: &str,
    challenge: &str,
) -> AppResult<String> {
    let mut url = endpoint(address, LOGIN_PATH)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &format!("{CALLBACK_SCHEME}://auth"))
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

#[derive(Deserialize)]
pub(crate) struct Tokens {
    pub(crate) access_token: String,
    pub(crate) expires_in: u64,
    pub(crate) refresh_token: String,
}

pub(crate) async fn exchange_code(
    address: &ServerAddress,
    code: &str,
    verifier: &str,
) -> AppResult<Tokens> {
    let url = endpoint(address, TOKEN_PATH)?;
    token_post(
        &url,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", &format!("{CALLBACK_SCHEME}://auth")),
        ],
    )
    .await
}

pub(crate) async fn refresh_tokens(
    address: &ServerAddress,
    refresh_token: &str,
) -> AppResult<Tokens> {
    let url = endpoint(address, TOKEN_PATH)?;
    token_post(
        &url,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
    )
    .await
}

async fn token_post(url: &Url, form: &[(&str, &str)]) -> AppResult<Tokens> {
    let body = {
        let mut pairings = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in form {
            pairings.append_pair(key, value);
        }
        pairings.finish()
    };
    let response = client(None)?
        .post(url.clone())
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| send_failed(url, &e))?;
    let status = response.status();
    log::info!("token request {url} answered {}", status.as_u16());
    if status == StatusCode::BAD_REQUEST {
        let body: serde_json::Value = response.json().await.unwrap_or_default();
        if body.get("error").and_then(serde_json::Value::as_str) == Some("invalid_grant") {
            return Err(AppError::TokenRejected);
        }
        return Err(AppError::ServerFailed {
            status: status.as_u16(),
        });
    }
    if !status.is_success() {
        return Err(AppError::ServerFailed {
            status: status.as_u16(),
        });
    }
    response
        .json::<Tokens>()
        .await
        .map_err(|e| AppError::NotChalie {
            message: format!("{url} did not hand over tokens: {e}"),
        })
}

pub(crate) async fn update(address: &ServerAddress, token: &str) -> AppResult<bool> {
    let url = endpoint(address, UPDATE_PATH)?;
    let response = client(None)?
        .post(url.clone())
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| send_failed(&url, &e))?;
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
