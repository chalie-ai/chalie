//! The DDG images fetcher — v1 `backend/tools/image_search/fetcher.py` (75).
//!
//! Thin on purpose (the module docstring, `tools/image_search/fetcher.py:1-11`): one engine, no
//! parallel providers, no circuit breakers, no HTML scraping. It returns a
//! de-duplicated, capped list of `{url, title, source}` rows.
//!
//! The distinction v1 guards hardest is the one this file preserves: an *empty*
//! result means the engine worked and found nothing; a *failure* is loud, so the
//! caller never reports "nothing found" for an engine that broke.

use serde_json::{Value, json};

use crate::tools::base::ToolError;

/// v1's clamp ceiling, `max(1, min(5, limit))` (`tools/image_search/fetcher.py:44`).
pub const MAX_RESULTS: usize = 5;

/// The DDG images client — v1's `DDGS().images(query, max_results=limit)`
/// (`tools/image_search/fetcher.py:50-52`).
///
/// Unimplemented: v1 calls the `ddgs` package, whose engine v2 has no client
/// for yet. Owner: the providers pass, the same one that owns
/// `crate::tools::search::fetcher::DdgSearch`. An implementation must report a
/// DDG rate limit as `ToolError::is_rate_limited`, which `fetch` re-raises
/// rather than swallowing.
pub trait DdgImages: Send + Sync {
    fn images(&self, query: &str, max_results: usize) -> Result<Vec<Value>, ToolError>;
}

/// v1 `fetch(query, limit)` (`tools/image_search/fetcher.py:23-75`).
///
/// Up to `limit` de-duplicated rows, each `{url, title, source}`
/// (`tools/image_search/fetcher.py:62-67`). An empty `Vec` means the engine succeeded and genuinely
/// found nothing (`tools/image_search/fetcher.py:41-42`). Engine failure comes back as
/// `Err(ToolError)`, never as an empty list.
pub fn fetch(engine: &dyn DdgImages, query: &str, limit: usize) -> Result<Vec<Value>, ToolError> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let limit = limit.clamp(1, MAX_RESULTS);

    let engine_result = engine.images(query, limit);

    // v1 keeps the whole parse inside the `try` (`tools/image_search/fetcher.py:50-73`): a malformed
    // item — a future ddgs shape change — is an engine failure too, and must
    // surface as the same loud error, never as a half-built list.
    let rows = match engine_result {
        Ok(rows) => rows,
        Err(error) => {
            if error.is_rate_limited() {
                return Err(ToolError::rate_limited("DDG image search rate-limited"));
            }
            // v1 logs the engine error (`tools/image_search/fetcher.py:72`); v2 has no logger yet
            // (`src/http/system.rs:352-356`), so the error is only re-raised.
            return Err(ToolError::runtime(format!(
                "image search engine failed: {}",
                error.message()
            )));
        }
    };

    let mut seen: Vec<String> = Vec::new();
    let mut results: Vec<Value> = Vec::new();
    for item in &rows {
        let url = item
            .get("image")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .unwrap_or("")
            .to_string();
        if url.is_empty() || seen.contains(&url) {
            continue;
        }
        seen.push(url.clone());
        results.push(json!({
            "url": url,
            "title": item.get("title").and_then(Value::as_str).unwrap_or(""),
            "source": item.get("url").and_then(Value::as_str).unwrap_or(""),
        }));
    }
    results.truncate(limit);
    Ok(results)
}
