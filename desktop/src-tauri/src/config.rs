use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Url};

use crate::error::{AppError, AppResult, INVALID_ADDRESS_PREFIX};

pub(crate) const DEFAULT_PORT: u16 = 31025;
#[cfg(desktop)]
pub(crate) const LOCAL_HOST: &str = "localhost";

const CONFIG_FILE_NAME: &str = "config.json";
const CONFIG_TEMP_FILE_NAME: &str = "config.json.tmp";
#[cfg(desktop)]
const LOOPBACK_IPV4: &str = "127.0.0.1";
#[cfg(desktop)]
const LOOPBACK_IPV6: &str = "[::1]";
const HTTP_PORT: u16 = 80;
const HTTPS_PORT: u16 = 443;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Remote,
    Local,
}

impl Mode {
    #[cfg(desktop)]
    pub(crate) fn for_host(host: &str) -> Self {
        if [LOCAL_HOST, LOOPBACK_IPV4, LOOPBACK_IPV6]
            .iter()
            .any(|loopback| host.eq_ignore_ascii_case(loopback))
        {
            Self::Local
        } else {
            Self::Remote
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scheme {
    Http,
    Https,
}

impl Scheme {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }

    fn default_port(self) -> u16 {
        match self {
            Self::Http => HTTP_PORT,
            Self::Https => HTTPS_PORT,
        }
    }
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ServerAddress {
    scheme: Scheme,
    host: String,
    port: u16,
}

impl ServerAddress {
    #[cfg(desktop)]
    pub(crate) fn local() -> AppResult<Self> {
        Self::checked(Scheme::Http, LOCAL_HOST, DEFAULT_PORT)
    }

    pub(crate) fn parse(input: &str) -> AppResult<Self> {
        match Self::candidates(input)?.as_slice() {
            [address] => Ok(address.clone()),
            _ => Err(AppError::InvalidAddress {
                message: format!(
                    "{input:?} does not say which Chalie to reach: it needs a scheme of its own"
                ),
            }),
        }
    }

    pub(crate) fn candidates(input: &str) -> AppResult<Vec<Self>> {
        let (scheme, host, port) = Self::read(input)?;
        Ok(match (scheme, port) {
            (None, None) => vec![
                Self::checked(Scheme::Https, &host, HTTPS_PORT)?,
                Self::checked(Scheme::Http, &host, DEFAULT_PORT)?,
                Self::checked(Scheme::Http, &host, HTTP_PORT)?,
            ],
            (None, Some(port)) => vec![
                Self::checked(Scheme::Http, &host, port)?,
                Self::checked(Scheme::Https, &host, port)?,
            ],
            (Some(Scheme::Http), None) => vec![
                Self::checked(Scheme::Http, &host, DEFAULT_PORT)?,
                Self::checked(Scheme::Http, &host, HTTP_PORT)?,
            ],
            (Some(scheme), port) => {
                let port = port.unwrap_or_else(|| scheme.default_port());
                vec![Self::checked(scheme, &host, port)?]
            }
        })
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn scheme(&self) -> Scheme {
        self.scheme
    }

    pub(crate) fn base_url(&self) -> AppResult<Url> {
        written(self.scheme, &self.host, self.port)
    }

    fn read(input: &str) -> AppResult<(Option<Scheme>, String, Option<u16>)> {
        let typed = input.trim();
        let (scheme, rest) = stated_scheme(typed);
        let url = Url::parse(&format!("http://{rest}")).map_err(|_| refused(typed))?;
        let Some(host) = url
            .host_str()
            .map(|host| host.strip_suffix('.').unwrap_or(host))
        else {
            return Err(refused(typed));
        };
        let port = url
            .port()
            .or_else(|| rest.ends_with(":80").then_some(HTTP_PORT));
        let whole = url.path() == "/"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && !host.is_empty();
        if !whole {
            return Err(refused(typed));
        }
        Ok((scheme, host.to_lowercase(), port))
    }

    fn checked(scheme: Scheme, host: &str, port: u16) -> AppResult<Self> {
        let typed = format!("{scheme}://{host}:{port}/");
        let url = Url::parse(&typed).map_err(|_| refused(&typed))?;
        let Some(canonical) = url.host_str() else {
            return Err(refused(&typed));
        };
        let intact = url.scheme() == scheme.as_str()
            && url.port_or_known_default() == Some(port)
            && url.path() == "/"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && canonical.eq_ignore_ascii_case(host)
            && !canonical.ends_with('.');
        if !intact {
            return Err(refused(&typed));
        }
        Ok(Self {
            scheme,
            host: canonical.to_lowercase(),
            port,
        })
    }
}

fn written(scheme: Scheme, host: &str, port: u16) -> AppResult<Url> {
    Url::parse(&format!("{scheme}://{host}:{port}/")).map_err(|e| AppError::InvalidAddress {
        message: format!("{scheme}://{host}:{port}: {e}"),
    })
}

fn stated_scheme(input: &str) -> (Option<Scheme>, &str) {
    let bytes = input.as_bytes();
    for (prefix, scheme) in [("https://", Scheme::Https), ("http://", Scheme::Http)] {
        if bytes.len() >= prefix.len()
            && bytes[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
        {
            return (Some(scheme), &input[prefix.len()..]);
        }
    }
    (None, input)
}

fn refused(typed: &str) -> AppError {
    AppError::InvalidAddress {
        message: format!(
            "{typed:?} is not a Chalie address: enter a host name or IP address, with a port \
             only if it was changed, and no path"
        ),
    }
}

impl<'de> Deserialize<'de> for ServerAddress {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Stored {
            scheme: Option<Scheme>,
            host: String,
            port: u16,
        }
        let stored = Stored::deserialize(deserializer)?;
        Self::checked(
            stored.scheme.unwrap_or(Scheme::Http),
            &stored.host,
            stored.port,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.scheme == Scheme::Https && self.port == HTTPS_PORT {
            return write!(f, "{}://{}", self.scheme, self.host);
        }
        write!(f, "{}://{}:{}", self.scheme, self.host, self.port)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ServerConfig {
    #[serde(flatten)]
    pub(crate) address: ServerAddress,
    pub(crate) mode: Mode,
    #[serde(default)]
    pub(crate) refresh_token: Option<String>,
}

pub(crate) fn config_path(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app.path().app_config_dir().map_err(|e| AppError::Config {
        message: format!("no config directory: {e}"),
    })?;
    Ok(dir.join(CONFIG_FILE_NAME))
}

pub(crate) fn read(app: &AppHandle) -> AppResult<Option<ServerConfig>> {
    let path = config_path(app)?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(AppError::Config {
                message: format!("cannot read {}: {e}", path.display()),
            })
        }
    };
    let invalid = |problem: serde_json::Error| AppError::Config {
        message: format!(
            "{} is not a Chalie configuration: {}",
            path.display(),
            said_without_quoting_the_file(&problem)
        ),
    };
    let raw: serde_json::Value = serde_json::from_str(&text).map_err(&invalid)?;
    let stale = raw.get("username").is_some()
        || raw.get("password").is_some()
        || raw.get("token").is_some();
    let saved: ServerConfig = serde_json::from_value(raw).map_err(&invalid)?;
    if stale {
        match write(app, &saved) {
            Ok(()) => log::info!("the old saved credentials were removed from {}", path.display()),
            Err(problem) => {
                log::warn!("the old saved credentials could not be removed: {problem}")
            }
        }
    }
    Ok(Some(saved))
}

fn said_without_quoting_the_file(problem: &serde_json::Error) -> String {
    use serde_json::error::Category;

    const SAFE_TO_REPEAT: [&str; 2] = ["missing field `", INVALID_ADDRESS_PREFIX];
    let said = problem.to_string();
    if matches!(problem.classify(), Category::Syntax | Category::Eof) {
        return said;
    }
    let position = format!(" at line {} column {}", problem.line(), problem.column());
    let said = said.strip_suffix(&position).unwrap_or(said.as_str());
    if SAFE_TO_REPEAT.iter().any(|family| said.starts_with(family)) {
        return said.to_string();
    }
    "something in it is not what belongs there".to_string()
}

pub(crate) fn write(app: &AppHandle, config: &ServerConfig) -> AppResult<()> {
    let path = config_path(app)?;
    let dir = path.parent().ok_or_else(|| AppError::Config {
        message: format!("{} is not inside a directory", path.display()),
    })?;
    fs::create_dir_all(dir).map_err(|e| AppError::Config {
        message: format!("cannot create {}: {e}", dir.display()),
    })?;
    let text = serde_json::to_string_pretty(config).map_err(|e| AppError::Config {
        message: format!("cannot serialise the configuration: {e}"),
    })?;
    let temp = dir.join(CONFIG_TEMP_FILE_NAME);
    write_owner_only(&temp, &text).map_err(|e| AppError::Config {
        message: format!("cannot write {}: {e}", temp.display()),
    })?;
    fs::rename(&temp, &path).map_err(|e| AppError::Config {
        message: format!(
            "cannot move {} onto {}: {e}",
            temp.display(),
            path.display()
        ),
    })
}

fn write_owner_only(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    options.open(path)?.write_all(text.as_bytes())
}
