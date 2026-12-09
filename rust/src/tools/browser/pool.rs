//! The one browser, handed out as leases — v1 `backend/tools/browser/pool.py` (170).
//!
//! One browser process per app start; a tab lease hands a page to the agent and the
//! pool owns the process, not the caller. The lease wait is an explicit waiters table
//! with an in-process release signal, which is what v1's `_waiters` list + `_release`
//! Event are; v2 has no cross-process pub/sub for this and needs none.

use std::sync::Arc;

use crate::tools::base::ToolError;
use crate::tools::browser::cdp::CdpTransport;
use crate::tools::browser::tabs::Tab;

/// v1 `_IDLE_TTL` — a browser left alone for 5 minutes gets retired, so a long-lived
/// app does not hold a Chromium (and its RAM) for a session that ended (`pool.py:19`).
pub const IDLE_TTL: f64 = 300.0;

/// v1 `_QUEUE_POLL` — how often a waiting browser task re-checks its own `cancel()`
/// while it queues for the pool (`pool.py:25`).
pub const QUEUE_POLL: f64 = 30.0;

/// v1's `PageLoadError` (`session.py:52-57`): the page never came up.
///
/// It lives here rather than in `session.rs` because the pool raises it too — a lease
/// that times out waiting for a browser has the same shape as a navigation that
/// failed, and the caller cannot tell the two apart anyway (`pool.py:145`).
#[derive(Debug, Clone)]
pub struct PageLoadError {
    pub url: String,
    pub error: String,
}

impl PageLoadError {
    pub fn new(url: &str, error: &str) -> Self {
        PageLoadError {
            url: url.into(),
            error: error.into(),
        }
    }
}

impl std::fmt::Display for PageLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.url, self.error)
    }
}

impl std::error::Error for PageLoadError {}

/// The lease the pool hands out: one page plus the transport it rides. `Tab` holds it
/// so the page layer never has to know who owns the process (v1's `Tab.browser`).
pub struct Lease {
    pub transport: Arc<dyn CdpTransport>,
    pub page_id: String,
}

/// v1 `BrowserPool` (`pool.py:38-40`), as a trait: the agent and every browser tool
/// depend on the lease, not on the process.
pub trait Pool: Send + Sync {
    /// v1 `BrowserPool.acquire` (`pool.py:125-153`): wait for the browser, then take
    /// a fresh tab on it. v1 returns the raw CDP target id, which is a lie — it
    /// creates a tab without registering it in the tab registry, so the tab is
    /// invisible to the next call and never closed. Rust hands back a real `Tab`.
    fn lease(&self) -> Result<Tab, ToolError>;

    /// v1 `BrowserPool.close_idle` (`pool.py:112-123`).
    fn close_idle(&self);

    /// v1 `BrowserPool.has_leases` (`pool.py:108-110`).
    fn has_leases(&self) -> bool;

    /// v1 `BrowserPool.shutdown` (`pool.py:155-170`): stop queueing for a browser we
    /// are never going to get.
    fn shutdown(&self);

    /// v1 `BrowserPool.close` (`pool.py:144-155`).
    fn close(&self);
}

// ---------------------------------------------------------------------------
// Seams — the process half of v1's pool is not ported; the rest is below.
//
// `BrowserPool._browser`/`_browser_info`/`_starting`/`_waiters`/`_active`/`_last`/
// `_shutdown` (`pool.py:35-43`), the double-checked launch in `_browser_locked`
// (`pool.py:71-95`), the idle retire `_idle_too_long` (`pool.py:97-102`), the
// per-waiter cancel re-poll at `_QUEUE_POLL` (`pool.py:140-148`) and the exit join
// `_close`'s `join(timeout=_CLOSE_GRACE)` (`pool.py:144-155`) all sit behind
// `Pool`. The Chromium process, its stdio reader thread and the pid liveness check
// are v1 `cdp.py:219-505`; nothing in v2 starts a browser yet — the Chromium/CDP
// lane (decisions 55-56). Recorded as forks 34 and 41.
//
// The state that will live there is declared in Rust terms so the pass that
// implements it has a target, and the waiters table is a `Vec<Arc<Notify>>` rather
// than Python's list of `(future, event)` pairs:
//
//   pub struct PoolState {
//       browser: Option<Arc<dyn CdpTransport>>,   // pool.py:40 `_browser`
//       starting: bool,                           // pool.py:41 `_starting`
//       waiters: Vec<Arc<Notify>>,                // pool.py:43 `_waiters`
//       active: usize,                            // pool.py:44 `_active`
//       last: Option<i128>,                       // pool.py:46 `_last` (monotonic ns)
//       shutdown: bool,                           // pool.py:47 `_shutdown`
//   }
//
// and the watcher task is v1's `_loop` (`pool.py:96-143`) — one interval tick over
// `IDLE_TTL` plus a shutdown flag, which is laravel's `Tick`/`Ticks`
// (`laravel::task`), not a hand-rolled `tokio::spawn` loop.
// ---------------------------------------------------------------------------

/// v1 `get_pool()` (`pool.py:156-166`) — a lazily created singleton per process.
/// Rust keeps the same single handle; the registry wiring that hands it to the tools
/// is the agent runtime's job, not this module's.
pub fn get_pool() -> Option<Arc<dyn Pool>> {
    // No process-wide registry exists in v2 yet (the app container wires it). This
    // returns None rather than fabricating a browser: v1's `get_pool()` always
    // returns a pool object, but a pool that cannot start Chromium in v2 today would
    // only produce a `Browser not started` error at the first lease anyway.
    None
}
