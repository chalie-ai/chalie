use serde::{Serialize, Serializer};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(mobile)]
    #[error(transparent)]
    PluginInvoke(#[from] tauri::plugin::mobile::PluginInvokeError),
    #[cfg(desktop)]
    #[error("PERMISSION_DENIED")]
    PermissionDenied,
    #[cfg(desktop)]
    #[error("RECOGNIZER_UNAVAILABLE")]
    RecognizerUnavailable,
    #[cfg(desktop)]
    #[error("LOCALE_UNSUPPORTED")]
    LocaleUnsupported,
    #[cfg(desktop)]
    #[error("AUDIO_UNAVAILABLE")]
    AudioUnavailable,
    #[cfg(desktop)]
    #[error("START_FAILED")]
    StartFailed,
}

impl Serialize for Error {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.to_string().as_ref())
    }
}
