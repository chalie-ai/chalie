#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the sign-in was cancelled")]
    Cancelled,
    #[error("the sign-in sheet failed: {0}")]
    Failed(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(mobile)]
impl From<tauri::plugin::mobile::PluginInvokeError> for Error {
    fn from(error: tauri::plugin::mobile::PluginInvokeError) -> Self {
        match &error {
            tauri::plugin::mobile::PluginInvokeError::InvokeRejected(response)
                if response.message.as_deref() == Some(CANCELLED) =>
            {
                Error::Cancelled
            }
            _ => Error::Failed(error.to_string()),
        }
    }
}

#[cfg(mobile)]
const CANCELLED: &str = "CANCELLED";
