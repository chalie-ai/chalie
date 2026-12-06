//! v1: `backend/api/system.py` — the observability query args.

/// `?source=&offset=&q=` — `GET /api/system/observability/records`
/// (`system.py:265-277`). `source` is required and must be `graph` or `map`
/// (`400 "invalid source"`); `offset >= 0` else `400 "invalid offset"`; `q` is
/// truncated to 200 characters.
#[laravel::query]
pub struct RecordsQuery {
    pub source: Option<String>,
    #[default = 0]
    pub offset: i64,
    pub q: Option<String>,
}

/// `?window=&type=` — `GET /api/system/observability/token-usage`
/// (`system.py:355-358`). `window` must be `hour|day|week|month|lifetime`,
/// default `day`, else `422`; `type` is `foreground|background`.
#[laravel::query]
pub struct TokenUsageQuery {
    pub window: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}
