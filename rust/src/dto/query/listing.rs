use super::pagination;

/// v1 `Endpoint::_handle_all` (`api/endpoint.py:313-322`): `page` and `limit`
/// arrive as raw strings, because v1 REJECTS a value `int()` cannot read
/// (`400 "Invalid pagination"`) and the framework's query derive would silently
/// default it instead.
#[laravel::query]
pub struct Listing {
    pub page: Option<String>,
    pub limit: Option<String>,
}

impl Listing {
    /// v1 `Endpoint.max_limit` (`api/endpoint.py:84`), the plain-listing default.
    pub const MAX_LIMIT: u32 = 100;
    /// v1 `args.get("limit", "20")` (`api/endpoint.py:315`).
    pub const DEFAULT_LIMIT: i64 = 20;
    /// v1 `args.get("page", "1")` (`api/endpoint.py:314`).
    pub const MESSAGE: &str = "Invalid pagination";

    /// The three values one listing dispatch needs, from the one implementation
    /// of the rule in `super::pagination`.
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
