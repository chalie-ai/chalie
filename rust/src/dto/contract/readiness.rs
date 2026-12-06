use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Readiness {
    pub ready: bool,
}
