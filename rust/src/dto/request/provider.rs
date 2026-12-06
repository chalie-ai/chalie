//! v1: `backend/api/request/provider.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ProviderRequest {
    #[validate(min_length(1), max_length(200))]
    pub name: Option<String>,
    pub platform: Option<String>,
    #[validate(min_length(1), max_length(200))]
    pub model: Option<String>,
    pub host: Option<String>,
    pub api_key: Option<String>,
    pub dimensions: Option<i64>,
    pub timeout: Option<i64>,
    pub context_window: Option<i64>,
}
