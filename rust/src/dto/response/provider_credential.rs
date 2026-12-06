use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ProviderCredential {
    pub id: i64,
    pub api_key: Option<String>,
}
