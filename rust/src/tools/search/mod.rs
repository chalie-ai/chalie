//! The multi-provider search machinery — v1 `backend/tools/search/` (5 files,
//! 932 lines at tip `3e356f5d`).
//!
//! `fetcher` runs one provider (breaker, gate, request, status) and the pool that
//! runs several at once; `transformers` turns each response body into the flat
//! result rows v1 hands on, per format; `render` lays those rows out as v1's
//! single flat text block for the LLM; `router` is the vector cache that decides
//! which three providers are worth calling.
//!
//! The seams: `fetcher::ProviderHttp` (v1's blocking `requests`), `fetcher::DdgSearch`
//! (the `ddgs` client), `router::Embedder` (the embedding provider) and
//! `router::RouterStore` (the `query_cache` table). None are implemented here —
//! see `rust/plan/turn-loop-waves.md`.

pub mod fetcher;
pub mod render;
pub mod router;
pub mod transformers;

pub use fetcher::{
    Breakers, DdgSearch, Provider, ProviderHttp, RateGate, Response, fetch_ddg_fallback, fetch_one,
    fetch_providers,
};
pub use render::{NO_RESULTS, neutralize, render_records};
pub use router::{Embedder, Route, RouterStore, route_query};
pub use transformers::{ResponseFormat, SearchFormats};
