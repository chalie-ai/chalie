use super::pagination;

/// v1 `Endpoint::_handle_all` for the threads feed: `page`/`limit` are raw
/// strings so v1's `400 "Invalid pagination"` on an unreadable value survives.
#[laravel::query]
pub struct ThreadListQuery {
    pub channel: Option<String>,
    pub page: Option<String>,
    pub limit: Option<String>,
    pub q: Option<String>,
    pub archived: Option<String>,
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

impl ThreadListQuery {
    /// v1 `ThreadsEndpoint.max_limit = 120` (`api/endpoints/threads.py:62`). The
    /// clamp and the malformed-value 400 are `super::pagination` — the crate's
    /// only implementation of `Endpoint::_handle_all`.
    pub const MAX_LIMIT: u32 = 120;
    pub const DEFAULT_LIMIT: i64 = 20;
    pub const MESSAGE: &str = "Invalid pagination";

    pub fn window(&self) -> laravel::Result<(u32, u32, u32)> {
        pagination(
            self.limit.as_deref(),
            self.page.as_deref(),
            Self::DEFAULT_LIMIT,
            Self::MAX_LIMIT,
            Self::MESSAGE,
        )
    }
}

#[laravel::query]
pub struct ThreadBatchQuery {
    pub channel: Option<String>,
    #[serde(rename = "id[]")]
    pub id: Option<Vec<String>>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

#[laravel::query]
pub struct ThreadActionQuery {
    pub channel: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

#[laravel::query]
pub struct TurnTargetQuery {
    pub channel: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}
