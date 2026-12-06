use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ProviderRole {
    pub provider: Option<crate::dto::response::provider::Provider>,
    pub source: String,
}
