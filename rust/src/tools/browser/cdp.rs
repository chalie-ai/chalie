//! Chrome DevTools Protocol transport — v1 `backend/tools/browser/cdp.py` (504).
//!
//! The single primitive: find/launch Chromium, pipe JSON over stdio, read frames,
//! route them to the connection that asked, fan events out to subscribers. There is
//! deliberately no third pipe here — a stderr pipe on a synchronous stdio subprocess
//! deadlocks as soon as Chrome fills it (`cdp.py:484-492`).

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::tools::base::ToolError;

/// v1 `COMMAND_TIMEOUT` — a command this slow is not coming back (`cdp.py:43`).
pub const COMMAND_TIMEOUT: f64 = 30.0;

/// v1 `_STARTUP_TIMEOUT` (`cdp.py:44`).
pub const STARTUP_TIMEOUT: f64 = 30.0;

/// v1 `_CLOSE_GRACE` (`cdp.py:45`).
pub const CLOSE_GRACE: f64 = 5.0;

/// v1 `_STDERR_TAIL` (`cdp.py:46`).
pub const STDERR_TAIL: usize = 1_000;

/// DIVERGENCE from tip, recorded here: v1 `_POSTED_MEMORY` (`cdp.py:47`) is 256
/// *posted commands remembered by id* — the in-flight log cap — not 256 MB of address
/// space. Nothing at tip posts a memory flag. Re-check against `cdp.py:315-317`.
/// v1 `_POSTED_MEMORY` — 256 MB of virtual address space, posted once at startup so
/// the agent stops re-reading its own `memory` tool inside a browser task (`cdp.py:29`).
pub const POSTED_MEMORY: &str = "256 MB";

/// v1 `_LAUNCH_ARGS` (`cdp.py:53-116`).
pub const LAUNCH_ARGS: &[&str] = &[
    "--remote-debugging-port=0",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-background-networking",
    "--disable-sync",
    "--disable-default-apps",
    "--disable-extensions",
    "--metrics-recording-only",
    "--mute-audio",
    "--no-service-autorun",
    "--password-store=basic",
    // Without this the renderer is composited offscreen at whatever scale the
    // surface layer likes, and `Page.captureScreenshot` comes back blurry while the
    // page itself lays out fine (`cdp.py:43-45`).
    "--disable-gpu",
    "--hide-scrollbars",
    "--force-color-profile=srgb",
];

/// v1 `_UNQUEUED` — events the agent must never be made to wait behind; they go
/// straight to the browser surface over the WebSocket (`cdp.py:50-57`).
pub const UNQUEUED: &[&str] = &[
    "Page.javascriptDialogOpening",
    "Page.downloadWillBegin",
    "Page.downloadProgress",
    "Page.fileChooserOpened",
    "Page.windowOpen",
    "Page.crashed",
];

/// v1 `_WATCHED` — the only raw events worth surfacing in the agent's text output
/// (`cdp.py:59-62`).
pub const WATCHED: &[&str] = &["Page.javascriptDialogOpening", "Page.crashed"];

// v1 `_fd_above_4` (`cdp.py:209-218`) has no Rust port here: it walks the descriptor
// table with `os.get_inheritable`/`os.set_inheritable` and marks everything above
// stdio `FD_CLOEXEC` before the exec, because a browser spawned by the app keeps one
// end of a socketpair alive in its table and that keeps our own reading end open for
// ever after we exit. std has no `F_GETFD`/`F_SETFD`; this needs a `libc` dependency
// the crate does not have yet. Owner: the pass that owns `Launcher` below
// (`cdp.py:451-497`) — recorded as fork 26.

/// v1 `_get` — dot path into an object, or `None` (`cdp.py:172`).
pub fn get<'a>(payload: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = payload;
    for part in path.split('.') {
        match current {
            Value::Object(map) => {
                let next = map.get(part)?;
                current = next
            }
            _ => return None,
        }
    }
    Some(current)
}

/// v1 `_get_list` — dot path, or empty (`cdp.py:179-182`).
pub fn get_list<'a>(payload: &'a Value, path: &str) -> Vec<&'a Value> {
    match get(payload, path) {
        Some(Value::Array(items)) => items.iter().collect(),
        _ => Vec::new(),
    }
}

/// v1 `_get_objects` — dot path, keeping only the objects (`cdp.py:184-190`).
pub fn get_objects<'a>(payload: &'a Value, path: &str) -> Vec<&'a Value> {
    get_list(payload, path)
        .into_iter()
        .filter(|item| matches!(item, Value::Object(_)))
        .collect()
}

/// v1 `_find_executable` (`cdp.py:193-216`): prefer the pinned Playwright build —
/// it is the Chromium we are tested against and it carries its own codecs — then
/// fall back to whatever the system has.
pub fn find_executable() -> Option<String> {
    if let Some(pinned) = pinned_chromium() {
        return Some(pinned);
    }
    SYSTEM_CHROMIUM
        .iter()
        .find(|p| Path::new(p).exists())
        .copied()
        .map(String::from)
}

/// v1's `_CHROMIUM_FALLBACKS` (`cdp.py:64-76`).
const SYSTEM_CHROMIUM: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Google Chrome Beta.app/Contents/MacOS/Google Chrome Beta",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/snap/bin/chromium",
];

/// v1's `rglob("chrome")` under `~/.cache/ms-playwright`, newest launchable by mtime
/// (`cdp.py:78-120`). A glob in Rust, not a shell-out.
fn pinned_chromium() -> Option<String> {
    let root = dirs_home()?.join(".cache/ms-playwright");
    if !root.is_dir() {
        return None;
    }
    let mut found: Vec<(i128, String)> = Vec::new();
    if let Ok(entries) = glob_paths(&root, "*/chrome-linux/chrome") {
        for path in entries {
            if launchable(&path) {
                found.push((mtime(&path), path));
            }
        }
    }
    found.sort_by_key(|(stamp, _)| *stamp);
    found.into_iter().next_back().map(|(_, path)| path)
}

fn dirs_home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(std::path::PathBuf::from)
}

fn mtime(path: &str) -> i128 {
    let modified = std::fs::metadata(path).and_then(|m| m.modified());
    match modified {
        Ok(when) => when
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i128::try_from(d.as_nanos()).unwrap_or(0)),
        Err(_) => 0,
    }
}

fn launchable(path: &str) -> bool {
    std::fs::File::open(path).is_ok()
}

/// Minimal one-level `*` glob: `parent/*/rest`.
fn glob_paths(root: &Path, pattern: &str) -> Result<Vec<String>, std::io::Error> {
    let mut segments = pattern.split('/');
    let first = segments.next().unwrap_or("");
    let rest = segments.collect::<Vec<_>>();
    let mut out = Vec::new();
    if first == "*" {
        let sub = rest.join("/");
        for entry in std::fs::read_dir(root)? {
            let entry = entry?;
            if !entry.path().is_dir() {
                continue;
            }
            let next = entry.path();
            if sub.is_empty() {
                out.push(next.to_string_lossy().to_string());
            } else {
                out.extend(glob_paths(&next, &sub)?);
            }
        }
        return Ok(out);
    }
    let candidate = root.join(first);
    if rest.is_empty() {
        if candidate.exists() {
            out.push(candidate.to_string_lossy().to_string());
        }
    } else if candidate.is_dir() {
        out.extend(glob_paths(&candidate, &rest.join("/"))?);
    }
    Ok(out)
}

/// The Chromium side of v1's `Browser` (`cdp.py:219-504`) as the one dependency the
/// pool, the tabs and the live viewer all take.
///
/// This is a seam, not a port: the JSON-RPC pipe, the reader thread and the
/// request/reply table are v1 `cdp.py:219-504` and are owned by the Chromium/CDP
/// lane — decisions 55-56 (bundle Chromium, run the transport). No wave owns it: W4 is
/// `capabilities/`. Every
/// method below is v1's own, with the line it comes from; nothing is invented, and
/// nothing here is given a fake body.
pub trait CdpTransport: Send + Sync {
    /// v1 `Browser.connected` (`cdp.py:280-281`): is the pipe still up.
    fn connected(&self) -> bool;

    /// v1 `Browser.send` (`cdp.py:283-307`): one request, one reply, `COMMAND_TIMEOUT`
    /// to answer, `BrowserError` (`cdp.py:143`) otherwise.
    ///
    /// A detached target answers with a CDP error reply; this is where v1's
    /// `BrowserError` becomes our closed sentinel (`ToolError::browser`) so no caller
    /// has to recognise a JSON-RPC shape (fork 23).
    fn send(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: &Value,
    ) -> Result<Value, ToolError>;

    /// v1 `Browser.post` (`cdp.py:309-321`): one command, no reply waited for; a lost
    /// browser drops it. `_POSTED_MEMORY` (`cdp.py:315-317`) caps the in-flight log.
    fn post(&self, session_id: Option<&str>, method: &str, params: &Value);

    /// v1 `Browser.attach` (`cdp.py:333-341`): bind a target to a session, queueing
    /// its events unless the caller only wants a listener.
    fn attach(&self, target_id: &str, queue: bool) -> String;

    /// v1 `Browser.watch` (`cdp.py:343-351`): hand this session's watched events to a
    /// listener; v1 passes `None` to stop, Rust returns the `Unwatch` handle.
    fn watch(&self, session_id: &str, sink: Arc<dyn EventSink>) -> Unwatch;

    /// v1 `Browser.release` (`cdp.py:353-359`): stop queueing and watching.
    fn release(&self, session_id: &str);

    /// v1 `Browser.events` (`cdp.py:361-371`): drain the session's queue, waiting up
    /// to `timeout` for the first one.
    fn events(&self, session_id: &str, timeout: f64) -> Vec<Event>;

    /// v1 `Browser.close` (`cdp.py:373-397`): the polite `Browser.close`, then the
    /// grace, then the kill.
    fn close(&self);
}

/// The event subscriber — v1's `Listener = Callable[[Event], None]` (`cdp.py:155`).
///
/// v1 gives every subscriber the raw notification and lets each re-parse the
/// envelope; four surfaces wanting the same frame parse it four times. Rust hands
/// over the pre-parsed `Event` once (fork 23). Unimplemented here: the reader thread
/// that feeds it is v1 `cdp.py:422-440` and belongs to the Chromium/CDP lane.
pub trait EventSink: Send + Sync {
    fn on_event(&self, event: &Event);
}

/// The event handle a subscriber receives. v1's `Event` (`cdp.py:147-169`) keeps the
/// raw notification; Rust parses the envelope once and keeps the tail of the stderr
/// ring buffer out of it.
#[derive(Debug, Clone)]
pub struct Event {
    pub method: String,
    pub params: Value,
    pub session_id: Option<String>,
}

impl Event {
    pub fn get(&self, path: &str) -> Option<&Value> {
        get(&self.params, path)
    }

    pub fn get_dict(&self, path: &str) -> Option<&Value> {
        match self.get(path) {
            Some(v @ Value::Object(_)) => Some(v),
            _ => None,
        }
    }
}

/// Handle returned by `CdpTransport::watch`.
pub struct Unwatch {
    closer: Option<Box<dyn FnOnce() + Send + Sync + 'static>>,
}

impl Unwatch {
    pub fn new(closer: impl FnOnce() + Send + Sync + 'static) -> Self {
        Unwatch {
            closer: Some(Box::new(closer)),
        }
    }
}

impl Drop for Unwatch {
    fn drop(&mut self) {
        if let Some(closer) = self.closer.take() {
            closer();
        }
    }
}

/// v1's `close_browser` tool (`session.py:248-262`) needs one handle to close: the
/// pool, not the tab it took a lease from.
pub trait BrowserCloser: Send + Sync {
    fn close_browser(&self);
}

/// v1's `_runtime_call`/`_call` (`session.py:636-641`) is a `Runtime.callFunctionOn`
/// envelope builder with three call sites and two different id conventions
/// (`objectId`, then the `remoteObject.objectId`). It is the one place that knows the
/// shape, so the JS is handed in and the reply is unwrapped here.
pub fn call_function_on(object_id: &str, function: &str, args: &[Value]) -> Value {
    let mut params = json!({
        "functionDeclaration": function,
        "arguments": args,
        "returnByValue": true,
        "awaitPromise": true
    });
    if object_id == "globalThis" {
        params["objectId"] = Value::String("globalThis".into());
    } else {
        params["objectId"] = Value::String(object_id.into());
    }
    json!({"method": "Runtime.callFunctionOn", "params": params})
}
