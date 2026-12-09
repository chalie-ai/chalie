//! The headless-browser machinery — v1 `backend/tools/browser/` (6 files,
//! 2,068 lines at tip `3e356f5d`).
//!
//! Five modules, the same split as v1: `cdp` is the process and the DevTools
//! wire, `pool` the leases that keep one browser per chat, `tabs` the page
//! objects and their event wiring, `session` the turn-scoped verb family the
//! agent calls, `screencast` the live frame surface.
//!
//! Every subsystem v1 reaches that v2 does not have yet is a trait here, left
//! unimplemented, naming its v1 `file:line` and the pass that owns it:
//! the DevTools wire (`cdp::CdpTransport`), the chromium process
//! (`cdp::BrowserCloser` plus the `libc` notes in `cdp`), the page bridge
//! (`session::PageBridge`), the browser frame (`session::ViewSurface`), and the
//! lease holder (`pool::Pool`).

pub mod cdp;
pub mod pool;
pub mod screencast;
pub mod session;
pub mod tabs;

pub use cdp::{BrowserCloser, CdpTransport, Event, Unwatch};
pub use pool::{Lease, PageLoadError, Pool, get_pool};
pub use screencast::{Frame, Viewer};
pub use session::{
    BrowserCore, BrowserVerb, PageBridge, PageSession, PageSessions, ScrollView, Target,
    TargetKind, Verb, ViewSurface,
};
pub use tabs::{CertBlock, Opener, PageInfo, Tab, Tabs, VIEWPORT_HEIGHT, VIEWPORT_WIDTH};
