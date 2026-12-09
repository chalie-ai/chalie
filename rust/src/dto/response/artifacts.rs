use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ArtifactResponse {
    pub name: String,
    pub visibility: String,
    pub modified: String,
}
