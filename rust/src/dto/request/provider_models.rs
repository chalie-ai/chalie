//! v1: `backend/api/request/provider_models.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ListModelsRequest {
    pub provider_id: Option<i64>,
    #[validate(required)]
    pub platform: String,
    pub host: Option<String>,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ProviderTestRequest {
    pub provider_id: Option<i64>,
    pub platform: Option<String>,
    pub model: Option<String>,
    pub host: Option<String>,
    pub api_key: Option<String>,
}
