//! The image-search backend — v1 `backend/tools/image_search/` (2 files, 75 lines
//! at tip `3e356f5d`; its `__init__.py` is empty).
//!
//! One engine, no fan-out: DDG images. The tool itself (`image_search` in
//! v1's `AgentTools`) is W1's, at `crate::agent::tools::ImageSearchAbility`; this
//! is only the fetcher it calls.

pub mod fetcher;

pub use fetcher::{DdgImages, MAX_RESULTS, fetch};
