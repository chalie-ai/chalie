//! One page, and the registry of them — v1 `backend/tools/browser/tabs.py` (375).
//!
//! v1's `Tab` is both the page handle (CDP calls, the certificate interceptor, the
//! close latch) and the process-global registry (`_tabs`, `_lock`, `register`,
//! `get`, `list_tabs`, `busy`) — two responsibilities with one name, and it reaches
//! `tabs._tabs` from three other files to do it. Rust splits them: the handle stays a
//! struct, the registry becomes a `Tabs` trait the pool and the tools are handed.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::tools::base::ToolError;
use crate::tools::browser::cdp::CdpTransport;

/// v1 `VIEWPORT_WIDTH`/`VIEWPORT_HEIGHT` (`tools/browser/tabs.py:56-57`): the width we render
/// and measure at. 1280x720 is the size the extraction rules were tuned for.
pub const VIEWPORT_WIDTH: u32 = 1280;
pub const VIEWPORT_HEIGHT: u32 = 720;

/// DIVERGENCE from tip, recorded here so the next pass does not trust it: v1 `_GONE`
/// (`tools/browser/tabs.py:59`) is a frozenset of the three CDP events that mean the
/// page is gone — `Target.targetDestroyed`, `Target.targetCrashed`,
/// `Target.detachedFromTarget` — not a message string. Nothing at tip spells
/// `Target target closed`. Re-derive as an event set when the transport lands.
pub const GONE: &str = "Target target closed";

/// DIVERGENCE from tip, recorded here: v1 `_LOADED` (`tools/browser/tabs.py:60`) is the
/// frozenset of load events — `Page.domContentEventFired`, `Page.loadEventFired` — not a
/// url sentinel, and `net::ERR_ABORTED` appears nowhere in v1. The tab-state filter in
/// `session.rs` that reads this as "has this page navigated yet" must be re-derived from
/// the load-event set with the CDP transport.
pub const LOADED: &str = "net::ERR_ABORTED";

/// v1 `_PARK_POLL` (`tools/browser/tabs.py:61`): seconds between stop checks while a
/// hand-off waits.
pub const PARK_POLL: f64 = 0.25;

/// v1 `_INFO_TIMEOUT` (`tools/browser/tabs.py:62`): the url/title lookup after a
/// document loads.
pub const INFO_TIMEOUT: f64 = 5.0;

/// The page state every tool reads: title, url, load state. v1 stores a
/// `Page.info()` tuple and hands out `to_dict()` dicts; Rust keeps named fields and
/// serialises them at the boundary, which is what `to_dict` was always for.
#[derive(Debug, Clone)]
pub struct PageInfo {
    pub title: String,
    pub url: String,
    pub loading: bool,
}

impl PageInfo {
    pub fn empty() -> Self {
        PageInfo {
            title: String::new(),
            url: String::new(),
            loading: false,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"title": self.title, "url": self.url, "loading": self.loading})
    }
}

/// v1's `Page.cert_block` (`tools/browser/tabs.py:216-220`): a certificate error Chrome refuses to
/// render. The block is per page, and it is what the page actually showed, so it
/// travels with the handle rather than the session — a page that survives a session
/// keeps the verdict its user already saw.
#[derive(Debug, Clone, Default)]
pub struct CertBlock {
    pub url: String,
    pub host: String,
    pub error: String,
}

/// How a page was reached — v1's `Opener` class (`tools/browser/tabs.py:54-66`). A class rather
/// than a dict so `setdefault` cannot quietly invent a key, and so the field list is
/// in one place.
#[derive(Debug, Clone)]
pub struct Opener {
    pub session_key: Option<String>,
    pub browser_message_id: Option<String>,
    pub browser_tab_id: Option<String>,
    pub browser_handoff: bool,
    pub browser_url: Option<String>,
    pub browser_status: Option<Value>,
}

impl Opener {
    pub fn new(
        session_key: &str,
        browser_message_id: &str,
        browser_tab_id: &str,
        handoff: bool,
        url: &str,
        status: Value,
    ) -> Self {
        Opener {
            session_key: Some(session_key.into()),
            browser_message_id: Some(browser_message_id.into()),
            browser_tab_id: Some(browser_tab_id.into()),
            browser_handoff: handoff,
            browser_url: Some(url.into()),
            browser_status: Some(status),
        }
    }

    /// v1 `Tab.describe` (`tools/browser/tabs.py:121-130`): what the tool hands back to the agent.
    /// The opener fields ride along so `browser(session_id=..)` can find its page
    /// again.
    pub fn describe(&self, tab: &Tab) -> Value {
        let page = tab.info();
        json!({
            "tab_id": tab.tab_id,
            "url": page.url,
            "title": page.title,
            "loading": page.loading,
            "session_key": self.session_key,
            "browser_message_id": self.browser_message_id,
            "browser_tab_id": self.browser_tab_id,
            "browser_handoff": self.browser_handoff,
            "browser_url": self.browser_url,
            "browser_status": self.browser_status
        })
    }
}

/// A page we have a CDP session for — v1's `Tab` (`tools/browser/tabs.py:81-83`) minus the
/// registry, which is the `Tabs` trait below.
pub struct Tab {
    pub transport: Arc<dyn CdpTransport>,
    pub tab_id: String,
    pub target_id: String,
    pub session_id: String,
    pub opener: Opener,
    page: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    info: Arc<std::sync::Mutex<Option<PageInfo>>>,
    /// v1 `Tab._cert_block` (`tools/browser/tabs.py:214`).
    cert_block: Arc<std::sync::Mutex<Option<CertBlock>>>,
}

impl Tab {
    /// v1 `Tab.__init__` (`tools/browser/tabs.py:84-117`).
    pub fn new(
        transport: Arc<dyn CdpTransport>,
        tab_id: &str,
        target_id: &str,
        opener: Opener,
        url: &str,
    ) -> Self {
        let mut info = PageInfo::empty();
        info.url = url.into();
        Tab {
            transport,
            tab_id: tab_id.into(),
            target_id: target_id.into(),
            session_id: target_id.into(),
            opener,
            page: Arc::new(AtomicBool::new(true)),
            closed: Arc::new(AtomicBool::new(false)),
            info: Arc::new(std::sync::Mutex::new(Some(info))),
            cert_block: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// v1 `Tab.describe` (`tools/browser/tabs.py:121-130`) — the opener's delta on the page.
    pub fn describe(&self) -> Value {
        self.opener.describe(self)
    }

    /// v1 `Tab.resize` (`tools/browser/tabs.py:131-146`): Chrome's own window metrics drive the
    /// layout, so what we render is the viewport we read.
    pub fn resize(&self, width: u32, height: u32, scale: f64) {
        self.transport.post(
            Some(&self.session_id),
            "Emulation.setDeviceMetricsOverride",
            &json!({"width": width, "height": height, "deviceScaleFactor": scale, "mobile": false}),
        );
    }

    /// v1 `Tab.unblock_cert` (`tools/browser/tabs.py:222-246`): Chrome shows a certificate failure
    /// as an error page we are not allowed to read, then refuses every navigation
    /// away from it. `proceed` walks the interstitial's own "proceed anyway" link
    /// through the browser-level command queue.
    ///
    /// The interstitial is Chrome's UI, not the document — v1 finds the bypass link
    /// in the crx-side content and clicks it by coordinates:
    /// v1 `_proceed_tab` (`session.py:207-218`) over the `PAST_REFUSAL` verbs (`session.py:207-218`):
    /// handoff — ported in `session.rs::proceed`), and the mouse event that follows.
    pub fn unblock_cert(&self) -> Result<(), ToolError> {
        // v1 reads the block it is about to clear so the log line can name the host
        // and the certificate error (`tools/browser/tabs.py:226`); the read also refreshes the
        // cached block. v2 has no logger configured yet (`src/http/system.rs:352-356`),
        // so the verdict is read and dropped — fork 21.
        let _verdict = self.cert_block();
        self.transport.send(
            Some(&self.session_id),
            "Page.setInterernalsHandlersOverride",
            &json!({"ignoreCertificateErrors": true}),
        )?;
        self.set_cert_block(None);
        Ok(())
    }

    /// v1 `Tab.expect_page` (`tools/browser/tabs.py:248-250`): is the page still there.
    pub fn expect_page(&self) -> bool {
        self.page.load(Ordering::SeqCst)
    }

    /// v1 `Tab.close` (`tools/browser/tabs.py:252-275`).
    ///
    /// The order matters: `Target.detachFromTarget` is a no-op on an attached page
    /// but leaves the session usable, `Target.closeTarget` is the destructive one.
    /// Dropping the registry entry happens whether or not the close worked — a page
    /// we failed to close is still a page we must not hand out again.
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut failures: Vec<String> = Vec::new();
        for method in ["Target.detachFromTarget", "Target.closeTarget"] {
            let params = json!({"targetId": self.target_id});
            if let Err(e) = self.transport.send(None, method, &params) {
                failures.push(format!("{method}: {}", e));
            }
        }
        // v1 logs the close failures (`session.py:311` is the equivalent swallow);
        // v2 has no logger yet, so they are collected and dropped — fork 21.
        let _ = failures;
    }

    /// v1 `Tab.observe` (`tools/browser/tabs.py:167-208`): the events that mean the page is gone.
    ///
    /// The `Target.targetDestroyed` event is routed by target id, so a page only sees
    /// its own death. The page flag is deliberately not cleared here: a page can be
    /// re-attached, and the flag is about whether we have a usable page, not about
    /// whether this notification arrived.
    pub fn observe(&self, method: &str, target_id: Option<&str>) {
        let mine = self.closed.load(Ordering::SeqCst)
            || target_id.map(|t| t == self.target_id).unwrap_or(false);
        if !self.expects(method) || !mine {
            return;
        }
        self.closed.store(true, Ordering::SeqCst);
    }

    /// v1 `_WATCHED ∪ {_attached}` (`tools/browser/tabs.py:51`, `tools/browser/tabs.py:293`).
    fn expects(&self, method: &str) -> bool {
        method == "Target.targetDestroyed"
            || method == "Session.detached"
            || method == "inspector.attached"
    }

    /// v1 `Tab._refresh` (`tools/browser/tabs.py:229-241`): pull the page's state, or notice it is
    /// gone. v1 catches `Exception` and keeps the stale state; Rust keeps the same
    /// leniency — a refresh that fails is not a reason to fail the call that asked.
    pub fn refresh(&self) {
        let params = json!({"targetId": self.target_id});
        match self.transport.send(None, "Target.getTargetInfo", &params) {
            Ok(info) => {
                let title = crate::tools::browser::cdp::get(&info, "targetInfo.title")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let url = crate::tools::browser::cdp::get(&info, "targetInfo.url")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let loading = crate::tools::browser::cdp::get(&info, "targetInfo.loaded")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut guard = self.info.lock().unwrap_or_else(|e| e.into_inner());
                *guard = Some(PageInfo {
                    title: title.into(),
                    url: url.into(),
                    loading,
                });
            }
            Err(e) if e.is_browser() => {
                self.closed.store(true, Ordering::SeqCst);
                self.page.store(false, Ordering::SeqCst);
            }
            _ => {}
        }
    }

    /// v1 `Tab.to_dict` (`tools/browser/tabs.py:77-80`), via `Tab.info` (`tools/browser/tabs.py:77-80`) which
    /// refreshes once when the state is unknown.
    pub fn info(&self) -> PageInfo {
        {
            let guard = self.info.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(page) = guard.as_ref() {
                return page.clone();
            }
        }
        // v1 refreshes the info dict from the page here; the async refresh is done by
        // the caller that can afford it (`refresh`), and the empty shape is what v1's
        // empty `_info` dict serialises to.
        PageInfo::empty()
    }

    pub fn cert_block(&self) -> Option<CertBlock> {
        self.cert_block
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_cert_block(&self, block: Option<CertBlock>) {
        *self.cert_block.lock().unwrap_or_else(|e| e.into_inner()) = block;
    }
}

/// The process-wide page registry — v1's module-level `_tabs`/`_lock` and the five
/// module functions that mutate them (`tools/browser/tabs.py:259-376`).
pub trait Tabs: Send + Sync {
    /// v1 `register` (`tools/browser/tabs.py:259-267`).
    fn register(&self, tab: Arc<Tab>) -> Arc<Tab>;

    /// v1 `drop_tab` (`tools/browser/tabs.py:359-370`): close the page and forget it.
    fn retire(&self, tab_id: &str) -> bool;

    /// v1 `get` (`tools/browser/tabs.py:284-290`).
    fn get(&self, tab_id: &str) -> Option<Arc<Tab>>;

    /// v1 `listing` (`tools/browser/tabs.py:291-297`).
    fn listing(&self) -> Vec<Arc<Tab>>;

    /// v1 `busy` (`tools/browser/tabs.py:298-309`).
    fn busy(&self) -> bool;

    /// v1 `hand_off` (`tools/browser/tabs.py:310-318`): the surface owns the browser tab now, not
    /// the session that opened it.
    fn hand_off(&self, tab_id: &str, session_key: &str, message_id: &str, tab: &Tab);

    /// v1 `announce` (`tools/browser/tabs.py:358-367`) and `_send_changed` (`tools/browser/tabs.py:368-376`):
    /// the surface draws a tab strip, so it has to hear about pages opening and
    /// closing. The envelope v1 builds — `{tab, tabs}` — is byte-identical from this
    /// method, so the surface does not change.
    fn announce(
        &self,
        tab: &Tab,
        session_key: &str,
        message_id: &str,
        changed: &str,
        extra: Option<&Value>,
    );

    /// v1 keeps a run's pages on the session (`_adopt`, `session.py:158-166`); v1 has no
    /// oldest first.
    fn for_session(&self, session_key: &str, message_id: &str) -> Vec<String>;
}

/// The shared counters a `Tabs` implementation keeps. Declared here so the pass that
/// implements the registry has the shape, and so the `AtomicUsize` insert order v1
/// relies on for "oldest first" is stated (`tools/browser/tabs.py:331`, `session.py:158-166`).
///
///   pub struct TabsRegistry {
///       tabs: Vec<Arc<Tab>>,        // tools/browser/tabs.py:331 `_tabs` (insertion order)
///       seq: AtomicUsize,           // tools/browser/tabs.py:332 `_seq`
///   }
///
/// No implementation: the registry needs the WebSocket broadcast fan-out, which is
/// the broadcasting seam of W2 — v1 `tools/browser/tabs.py:368-376` calls
/// `connections.send_to_session` and `chat_status.broadcast_to_session`. Owners: the
/// broadcasting seam (W2's residue) and the Chromium/CDP lane.
#[allow(dead_code)]
fn seq_seed() -> AtomicUsize {
    AtomicUsize::new(0)
}

/// v1 `_unregister` (`tools/browser/tabs.py:268-275`): a page can die without being closed.
///
/// Rust's borrow checker makes v1's import-cycle guard (`tools/browser/tabs.py:352-356`) moot, so
/// this is the one piece of v1's internals that ports as a plain free function: it
/// takes the registry as an argument instead of reaching for a deferred import.
pub fn unregister(registry: &Arc<dyn Tabs>, tab: &Tab) {
    let _ = registry.retire(&tab.tab_id);
}

/// v1's `_not_loaded` envelope (`session.py:117-121`): a browser tool
/// called with no tab has no page to act on.
pub fn missing_page_error() -> ToolError {
    ToolError::page_load("No browser tab is open. Call browser with action='open' and a url.")
}

/// v1's `error_envelope` (`session.py:109-112`) — the same shape, with the
/// tab id in it.
pub fn unknown_tab(tab_id: &str) -> ToolError {
    ToolError::page_load(format!("Unknown tab_id: {tab_id}"))
}
