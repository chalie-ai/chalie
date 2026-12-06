//! v1: `backend/api/actions/policies/blocked.py:36` — the log window.

/// `?limit=` — 1-500, v1 default 50 and clamped both ends; non-numeric is
/// `400 "Invalid limit parameter"`.
#[laravel::query]
pub struct BlockedQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(500))]
    pub limit: u32,
}
