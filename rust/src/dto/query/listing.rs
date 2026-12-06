//! v1: `backend/api/endpoint.py:317-318` — `_handle_all` reads `page`, `limit`.
//!
//! v1 clamps `page >= 1` and `1 <= limit <= max_limit` and answers a
//! non-numeric value with `400 "Invalid pagination"`. `#[laravel::query]` is
//! lenient instead: an unparseable value falls back to the default. The 400 is
//! behaviour and returns with the handlers; the names and the 1/20 defaults are
//! the wire shape and are exact here.

/// `?page=&limit=` on every `/api/{slug}/all` listing.
#[laravel::query]
pub struct Listing {
    #[default = 1]
    pub page: u32,
    #[default = 20]
    pub limit: u32,
}
