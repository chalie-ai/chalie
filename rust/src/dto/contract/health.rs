use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub status: String,
    pub version: String,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ClientTelemetry {}
