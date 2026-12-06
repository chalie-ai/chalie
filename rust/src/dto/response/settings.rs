use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PersonalityResponse {
    pub tuple_: Vec<i64>,
    pub voice: String,
}
