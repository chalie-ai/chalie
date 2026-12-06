//! v1: `backend/api/response/settings.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PersonalityResponse {
    pub tuple_: Vec<i64>,
    pub voice: String,
}
