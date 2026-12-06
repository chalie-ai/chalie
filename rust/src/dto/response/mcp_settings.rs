use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct McpServerSettings {
    pub enabled: bool,
    pub port: i64,
    pub listening: bool,
    pub listening_port: Option<i64>,
    pub error: Option<String>,
}
