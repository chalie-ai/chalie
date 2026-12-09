//! W3 — the tools layer: v1 `backend/tools/` (16 files, 3,165 lines measured at
//! tip `3e356f5d` — the table is in `rust/plan/turn-loop-waves.md`).
//!
//! This is the layer *under* the ability spine W1 ported in `crate::agent`:
//! v1's abilities call these functions directly. It holds the headless-browser
//! machinery (`browser/` — a launched chromium driven over the DevTools
//! protocol), the multi-provider search machinery (`search/`), the image-search
//! fetcher (`image_search/`) and the magic-byte sniffer `image_preview` relies
//! on (`image_preview/`).
//!
//! Everything here is synchronous. v1's tools package is threaded, not async:
//! one daemon thread owns the browser and every page session
//! (`tools/browser/pool.py:1-16`), provider calls go out on a 3-worker pool over
//! blocking `requests` (`tools/search/fetcher.py:27,257`), and waits are
//! `Condition.wait_for` and `time.sleep`. Keeping the layer sync preserves those
//! ordering guarantees and keeps the registries' traits object-safe
//! (`dyn Trait` in an `Arc`, decision 63 idiom 3). The async boundary stays
//! where v1 has it: in the ability wrapper above this layer.
//!
//! Seams — behaviour v1 implements against a subsystem v2 does not have yet —
//! are declared here and left unimplemented, each naming its v1 `file:line` and
//! the pass that owns it. `rust/plan/agent-style-forks.md` rows 19-34 record the
//! judgements.

pub mod base;
pub mod browser;
pub mod image_preview;
pub mod image_search;
pub mod search;

pub use base::{Tool, ToolContext, ToolError, Tools};
pub use browser::{
    BrowserVerb, CdpTransport, Lease, PageLoadError, PageSession, PageSessions, Pool, Tab,
};
pub use image_preview::sniff_image;
pub use search::{ProviderHttp, ResponseFormat, SearchFormats};
