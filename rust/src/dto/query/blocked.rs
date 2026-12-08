use super::limit_only;

/// v1 `PoliciesBlocked.get` (`api/actions/policies/blocked.py:36-41`): `limit`
/// arrives raw — v1 answers `400 "Invalid limit parameter"` for a value `int()`
/// cannot read, which is not something the lenient query derive can express.
#[laravel::query]
pub struct BlockedQuery {
    pub limit: Option<String>,
}

impl BlockedQuery {
    /// v1 `max(1, min(limit, 500))` (`api/actions/policies/blocked.py:41`).
    pub const MAX_LIMIT: u32 = 500;
    /// v1 `args.get("limit", "50")` (`api/actions/policies/blocked.py:36`).
    pub const DEFAULT_LIMIT: i64 = 50;
    pub const MESSAGE: &str = "Invalid limit parameter";

    pub fn per_page(&self) -> laravel::Result<u32> {
        limit_only(
            self.limit.as_deref(),
            Self::DEFAULT_LIMIT,
            Self::MAX_LIMIT,
            Self::MESSAGE,
        )
    }
}
