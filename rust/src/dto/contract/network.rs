use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct NetworkState {
    pub deployment_domain: String,
    pub ssl_enabled: bool,
    pub ssl_cert_present: bool,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct NetworkUpdate {
    #[validate(max_length(253))]
    pub deployment_domain: String,
    pub ssl_enabled: bool,
    pub ssl_cert: Option<String>,
    pub ssl_key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkUpdateResult {
    pub ssl_enabled: bool,
    pub restarting: bool,
}
