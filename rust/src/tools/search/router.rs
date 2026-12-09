//! Search query router — v1 `backend/tools/search/router.py` (93).
//!
//! Semantic routing: embed the query, k-NN it against `example_embeddings` (vec0),
//! score each provider by the mean similarity of its best few examples, and keep the
//! winners that are close to the leader. The two things it reaches for — the embedding
//! model and the vector DB — are seams; the algorithm is ported exactly.

use crate::tools::base::ToolError;

/// v1 `_GAP` (`router.py:20`): max distance from the top score to still be selected.
pub const GAP: f64 = 0.10;

/// v1 `_MAX` (`router.py:21`): max providers returned.
pub const MAX: usize = 2;

/// v1 `_K` (`router.py:22`): k-NN depth.
pub const K: usize = 30;

/// v1 `_TOP_N` (`router.py:23`): top-N examples per provider for the mean score.
pub const TOP_N: usize = 3;

/// v1 `_MIN_SCORE` (`router.py:24`): below this is a routing miss.
pub const MIN_SCORE: f64 = 0.50;

/// v1 `_WEAK_SCORE` (`router.py:25`): below this, but at or above `_MIN_SCORE`, the
/// DuckDuckGo supplement fires.
pub const WEAK_SCORE: f64 = 0.60;

/// One routed provider — v1's `{"name", "score"}` dict (`router.py:29`).
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub name: String,
    pub score: f64,
}

/// The embedding model. v1 `services/embedding_service.py EmbeddingService.
/// generate_embedding` — a provider HTTP call, which is not in v2 yet: the providers
/// pass (the same pass that owns `ModelRunner`). The failure is swallowed exactly as
/// v1 swallows it (`router.py:34-38`: warn, then an empty routing result).
pub trait Embedder: Send + Sync {
    fn generate_embedding(&self, query: &str) -> Result<Vec<f32>, ToolError>;
}

/// The routing corpus: `example_embeddings` (vec0) joined to `provider_examples` and
/// `providers` in the search-providers database, whose path v1 takes from
/// `FileMapperService.get_search_providers_db_path()` (`router.py:19`).
///
/// Unimplemented: the vector tables are the database/vault lane's schema and
/// `sqlite-vec` is wired there, not here. v1 `router.py:44-58` (the `MATCH`/`k = ?`
/// query) and `router.py:61-65` (the rowid → provider map) are the two statements a
/// Rust implementation must issue. Owner: the database lane, requested in
/// `rust/plan/agent-style-forks.md` row 22.
pub trait RouterStore: Send + Sync {
    /// v1 `router.py:52-57`: `(rowid, distance)` for the k nearest examples, nearest
    /// first.
    fn nearest(&self, embedding: &[f32], k: usize) -> Result<Vec<(i64, f64)>, ToolError>;

    /// v1 `router.py:61-65`: example rowid → provider name.
    fn example_providers(&self) -> Result<Vec<(i64, String)>, ToolError>;
}

/// v1 `route_query` (`router.py:28-93`): route a query to its best providers, or
/// return nothing. Both of v1's `except Exception` blocks are the same shape here —
/// a failed dependency is a routing miss, never an error to the caller.
#[must_use]
pub fn route_query(embedder: &dyn Embedder, store: &dyn RouterStore, query: &str) -> Vec<Route> {
    let embedding = match embedder.generate_embedding(query) {
        Ok(embedding) => embedding,
        Err(error) => {
            log_router(&format!("embedding failed: {error}"));
            return Vec::new();
        }
    };
    let (hits, owners) = match store
        .nearest(&embedding, K)
        .and_then(|hits| store.example_providers().map(|owners| (hits, owners)))
    {
        Ok(pair) => pair,
        Err(error) => {
            log_router(&format!("routing query failed: {error}"));
            return Vec::new();
        }
    };
    if hits.is_empty() {
        return Vec::new();
    }

    // v1 `router.py:74-78`: similarities grouped by provider, cosine-ish similarity
    // from the vec0 distance.
    let names = owners
        .into_iter()
        .collect::<std::collections::HashMap<i64, String>>();
    let mut scores: std::collections::HashMap<String, Vec<f64>> = std::collections::HashMap::new();
    for (rowid, distance) in hits {
        if let Some(name) = names.get(&rowid) {
            scores
                .entry(name.clone())
                .or_default()
                .push((1.0 - distance / 2.0).max(0.0));
        }
    }
    if scores.is_empty() {
        return Vec::new();
    }

    // v1 `router.py:84-88`: top-N mean per provider, rounded to 4 dp, ranked.
    let mut ranked = scores
        .iter()
        .map(|(name, similarities)| {
            let best = top_mean(similarities);
            Route {
                name: name.clone(),
                score: round4(best),
            }
        })
        .collect::<Vec<Route>>();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score));

    // v1 `router.py:90-93`: a leader below the floor is a miss, not a weak answer.
    let top = ranked[0].score;
    if top < MIN_SCORE {
        log_router(&format!("routing_miss query=\"{query}\" top={top:.3}"));
        return Vec::new();
    }
    let selected = ranked
        .into_iter()
        .filter(|route| route.score >= top - GAP)
        .take(MAX)
        .collect::<Vec<Route>>();
    log_router(&format!(
        "routed \"{query}\" → {:?}",
        selected
            .iter()
            .map(|r| (&r.name, r.score))
            .collect::<Vec<_>>()
    ));
    selected
}

/// v1's `sum(sorted(s, reverse=True)[:_TOP_N]) / min(len(s), _TOP_N)` (`router.py:86`).
fn top_mean(similarities: &[f64]) -> f64 {
    let mut sorted = similarities.to_vec();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let kept = sorted.len().min(TOP_N);
    sorted.iter().take(kept).sum::<f64>() / f64::from(u32::try_from(kept).unwrap_or(u32::MAX))
}

/// v1's `round(x, 4)` — banker's rounding, unlike `f64::round`'s half-away-from-zero.
/// The scores are compared with `_GAP`, so a half-ulp difference is invisible; the
/// shape is kept because the score is also logged and shown.
fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// v1 logs through `logging.getLogger(__name__)`; v2 has no logger yet — see
/// `rust/plan/agent-style-forks.md` row 21.
fn log_router(_message: &str) {}
