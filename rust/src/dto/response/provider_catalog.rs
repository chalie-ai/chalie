use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub host: String,
    pub needs_key: bool,
    pub needs_host: bool,
}
