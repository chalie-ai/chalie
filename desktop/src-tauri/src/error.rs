use std::fmt;

use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AppError {
    InvalidAddress {
        message: String,
    },
    Unreachable {
        message: String,
    },
    NotChalie {
        message: String,
    },
    InvalidCredentials,
    RateLimited {
        retry_after_seconds: Option<u64>,
    },
    ServerFailed {
        status: u16,
    },
    Config {
        message: String,
    },
    Webview {
        message: String,
    },
    #[cfg(desktop)]
    InstallFailed {
        message: String,
    },
    #[cfg(desktop)]
    InstallRunning,
    #[cfg(desktop)]
    AlreadyRunning,
    #[cfg(desktop)]
    NotReady {
        message: String,
    },
    AccountExists,
    InvalidAccount {
        message: String,
    },
}

pub(crate) type AppResult<T> = Result<T, AppError>;

pub(crate) const INVALID_ADDRESS_PREFIX: &str = "invalid address: ";

#[cfg(desktop)]
pub(crate) const ALREADY_RUNNING: &str =
    "Chalie is already running on this computer on a different port. Choose it from the list instead.";

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress { message } => write!(f, "{INVALID_ADDRESS_PREFIX}{message}"),
            Self::Unreachable { message } => write!(f, "unreachable: {message}"),
            Self::NotChalie { message } => write!(f, "not a Chalie server: {message}"),
            Self::InvalidCredentials => f.write_str("invalid credentials"),
            Self::RateLimited {
                retry_after_seconds,
            } => match retry_after_seconds {
                Some(seconds) => write!(f, "rate limited, retry in {seconds}s"),
                None => f.write_str("rate limited"),
            },
            Self::ServerFailed { status } => write!(f, "the server answered {status}"),
            Self::Config { message } => write!(f, "configuration: {message}"),
            Self::Webview { message } => write!(f, "webview: {message}"),
            #[cfg(desktop)]
            Self::InstallFailed { message } => write!(f, "the install failed: {message}"),
            #[cfg(desktop)]
            Self::InstallRunning => f.write_str("an install is already running"),
            #[cfg(desktop)]
            Self::AlreadyRunning => f.write_str(ALREADY_RUNNING),
            #[cfg(desktop)]
            Self::NotReady { message } => write!(f, "Chalie is not answering yet: {message}"),
            Self::AccountExists => f.write_str("this Chalie already has an account"),
            Self::InvalidAccount { message } => {
                write!(f, "those account details were refused: {message}")
            }
        }
    }
}

impl std::error::Error for AppError {}
