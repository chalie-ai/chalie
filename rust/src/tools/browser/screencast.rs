//! The live page surface — v1 `backend/tools/browser/screencast.py` (170).
//!
//! One viewer per open browser frame: it drives Chrome's own screencast, pushes jpeg
//! frames at the requested rate, and takes keyboard/mouse/scroll from the surface.
//! The frame half (starting Chromium, `Page.startScreencast`, the compositor) is the
//! same Chromium/CDP seam as the rest of the browser family (decisions 55-56).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::tools::base::ToolError;
use crate::tools::browser::cdp::CdpTransport;
use crate::tools::browser::session::ViewSurface;
use crate::tools::browser::tabs::Tab;

/// v1 `_QUALITY` — jpeg quality of the screencast frames. 60 is what stays readable
/// at 1280 wide without choking the WebSocket (`screencast.py:22`).
pub const QUALITY: u32 = 60;

/// v1 `_MIN_SIZE` — below this the surface has no viewport to paint into, so there is
/// no point asking Chrome for frames at all (`screencast.py:23`).
pub const MIN_SIZE: u32 = 16;

/// v1 `_MAX_SCALE` — Retina surfaces ask for 2x; rendering at 2x costs four times the
/// pixels for a picture that is going to be jpeg-compressed anyway (`screencast.py:24`).
pub const MAX_SCALE: f64 = 2.0;

/// v1 `_HISTORY_TIMEOUT` — how long to wait for the page to hand over its last frame
/// when the surface opens (`screencast.py:25`).
pub const HISTORY_TIMEOUT: f64 = 5.0;

/// v1 `_IDLE_WAIT` — the wait for a frame before the surface is told nothing is
/// happening (`screencast.py:26`).
pub const IDLE_WAIT: f64 = 1.0;

/// v1 `_PING_AFTER` — an unresponsive page stops answering `Runtime.evaluate`; after
/// this long the surface gets a ping rather than silence (`screencast.py:27`).
pub const PING_AFTER: f64 = 30.0;

/// v1 `_KEY_DOWNS` (`screencast.py:53-55`): the key names that mean a key-down event
/// rather than a key-up. v1 `_KEY_DOWNS` (`screencast.py:53`) is exactly these two; a
/// list rather than a set because it is checked once per event.
pub const KEY_DOWNS: &[&str] = &["keyDown", "rawKeyDown"];

/// A frame: v1's `_meta` payload (`screencast.py:161-171`) — the jpeg plus where it
/// came from.
#[derive(Debug, Clone)]
pub struct Frame {
    pub data: String,
    pub metadata: Value,
}

/// One open browser frame — v1's `Viewer` (`screencast.py:56-58`).
///
/// The viewer is deliberately not a `Tool`: it has no name and the agent never calls
/// it. The surface opens it, and the tools only have to keep the page alive for it.
pub struct Viewer {
    pub transport: Arc<dyn CdpTransport>,
    pub surface: Arc<dyn ViewSurface>,
    pub tab: Arc<Tab>,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub every: u32,
    pub streaming: Arc<AtomicBool>,
}

impl Viewer {
    /// v1 `Viewer.__init__` (`screencast.py:59-64`).
    pub fn new(
        transport: Arc<dyn CdpTransport>,
        surface: Arc<dyn ViewSurface>,
        tab: Arc<Tab>,
        width: u32,
        height: u32,
        scale: f64,
        every: u32,
    ) -> Self {
        Viewer {
            transport,
            surface,
            tab,
            width: width.max(MIN_SIZE),
            height: height.max(MIN_SIZE),
            scale: scale.clamp(1.0, MAX_SCALE),
            every: every.max(1),
            streaming: Arc::new(AtomicBool::new(false)),
        }
    }

    /// v1 `Viewer.open` (`screencast.py:54-77`): the page, resized, with screencast on.
    ///
    /// `Page.startScreencast` is per-session, and the frames come back as
    /// `Page.screencastFrame` events that have to be acked or Chrome stops sending
    /// them; the ack is the transport's business, not ours.
    pub fn open(&self) -> Result<(), ToolError> {
        self.tab.resize(self.width, self.height, self.scale);
        self.transport.send(
            Some(&self.tab.session_id),
            "Page.startScreencast",
            &json!({"format": "jpeg", "quality": QUALITY, "maxWidth": self.width, "maxHeight": self.height, "everyNthFrame": self.every}),
        )?;
        self.streaming.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// v1 `Viewer.resize` (`screencast.py:79-97`): the surface changed size.
    ///
    /// Chrome only re-renders a screencast when something changes, so a resize that
    /// changes nothing visible produces no frame — which is why the surface asks for
    /// one explicitly after a resize.
    pub fn resize(&self, width: u32, height: u32, scale: f64) -> Result<(), ToolError> {
        let width = width.max(MIN_SIZE);
        let height = height.max(MIN_SIZE);
        let scale = scale.clamp(1.0, MAX_SCALE);
        self.tab.resize(width, height, scale);
        self.transport.send(
            Some(&self.tab.session_id),
            "Page.startScreencast",
            &json!({"format": "jpeg", "quality": QUALITY, "maxWidth": width, "maxHeight": height, "everyNthFrame": self.every}),
        )?;
        Ok(())
    }

    /// v1 `Viewer.input` (`screencast.py:99-141`): keyboard, mouse and wheel, verbatim
    /// from the surface, because Chrome's own event shapes are what the page expects.
    ///
    /// v1 validates the event type against `_KEY_DOWNS`/`_MOUSE_TYPES` and drops
    /// anything else; the table below is that check without an if-chain.
    pub fn input(&self, event: &Value) -> Result<(), ToolError> {
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        let method = INPUTS
            .iter()
            .find(|(name, _)| *name == kind)
            .map(|(_, method)| *method);
        let Some(method) = method else {
            return Err(ToolError::browser(format!(
                "Unsupported input event: {kind}"
            )));
        };
        let mut params = event.clone();
        params.as_object_mut().map(|map| map.remove("type"));
        self.transport
            .send(Some(&self.tab.session_id), method, &params)?;
        Ok(())
    }

    /// v1 `Viewer.close` (`screencast.py:107-117`): stop the frames before the page
    /// goes away, or the transport logs a write to a dead session on every exit.
    pub fn close(&self) {
        if !self.streaming.swap(false, Ordering::SeqCst) {
            return;
        }
        let _ = self.transport.send(
            Some(&self.tab.session_id),
            "Page.stopScreencast",
            &json!({}),
        );
    }

    /// v1 `Viewer.alive` (`screencast.py:160-161`).
    pub fn alive(&self) -> bool {
        self.streaming.load(Ordering::SeqCst)
    }

    /// v1 `_start` (`screencast.py:118-122`): the frame pump, which is a task in v1.
    ///
    /// Left as the seam it belongs to: the frame loop needs the runtime's timer and
    /// the WebSocket push, both other lanes' work. v1's order is: subscribe to
    /// `Page.screencastFrame`, send the surface the last frame it has (within
    /// `_HISTORY_TIMEOUT`), then keep sending frames and ack them until the viewer is
    /// closed; `_PING_AFTER` of silence becomes a `Runtime.evaluate` ping to find out
    /// whether the page is wedged.
    pub fn pump(&self) -> Result<(), ToolError> {
        Err(ToolError::browser(
            "screencast frame pump is unimplemented: v1 screencast.py:123-160 (stream loop + _PING_AFTER probe), owner the Chromium/CDP lane",
        ))
    }
}

/// v1's event-type validation (`screencast.py:104-124`), as a table.
const INPUTS: &[(&str, &str)] = &[
    ("keyDown", "Input.dispatchKeyEvent"),
    ("rawKeyDown", "Input.dispatchKeyEvent"),
    ("keyUp", "Input.dispatchKeyEvent"),
    ("char", "Input.dispatchKeyEvent"),
    ("mousePressed", "Input.dispatchMouseEvent"),
    ("mouseReleased", "Input.dispatchMouseEvent"),
    ("mouseMoved", "Input.dispatchMouseEvent"),
    ("mouseWheel", "Input.dispatchMouseEvent"),
];

// v1's `browser_view`/`browser_quit` pair (`session.py:66-76`) reaches this
// through the session; the surface half — `connections.send_to_session` with the
// frame and the quit — is the `ViewSurface` seam in `session.rs`.
