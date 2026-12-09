use super::offset_only;

/// v1 tip `api/system.py:207-218`: `offset` is parsed with Python's `int()` —
/// malformed OR negative is `400 "invalid offset"` — and `q` is stripped then
/// truncated to 200 characters. There is no `source` parameter at tip: the
/// memory index is one page of `memories` (decision row 43 = B, 8 Dec).
#[laravel::query]
pub struct RecordsQuery {
    pub offset: Option<String>,
    pub q: Option<String>,
}

impl RecordsQuery {
    pub const MESSAGE: &str = "invalid offset";

    pub fn offset(&self) -> laravel::Result<i64> {
        offset_only(self.offset.as_deref(), Self::MESSAGE)
    }
}

/// v1 tip `api/system.py:280-291` takes one parameter only: `window`, default
/// `day`. The old `type` filter went with the `type` column (decision 68).
#[laravel::query]
pub struct TokenUsageQuery {
    pub window: Option<String>,
}
