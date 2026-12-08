use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PersonalityResponse {
    #[serde(rename = "tuple")]
    pub tuple_: Vec<i64>,
    pub voice: String,
}

/// v1 tip `api/response/settings.py:24-28`: the idle window in days, or null
/// when the sweep is off — off is the absence of a `settings` row, so there is
/// no `False`/`0` sentinel.
#[derive(Debug, Clone, Serialize)]
pub struct AutoArchiveResponse {
    pub days: Option<i64>,
}
