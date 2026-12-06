//! v1: `backend/api/actions/memory/search.py:39` — the search query arg.

/// `?q=` — required, non-blank after stripping. v1 answers
/// `400 "q is required"` / `400 "q must not be empty"`.
#[laravel::query]
pub struct MemorySearchQuery {
    pub q: Option<String>,
}
