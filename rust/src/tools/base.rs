//! The shared base of the tools layer — W3.
//!
//! v1 `backend/tools/` declares no ABC: every entry point is a module-level
//! function (`tools/browser/session.py:58 run_verb`, `:82 open_tab`,
//! `tools/search/router.py:29 route_query`, `tools/search/fetcher.py:224
//! fetch_providers`, `tools/image_search/fetcher.py:23 fetch`,
//! `tools/image_preview/sniff.py:50 sniff_image`). The base v1 does have for a
//! tool is `backend/abilities/_ability.py:33 class Ability(ABC, Generic[B])` (126
//! lines), which W1
//! ported as `crate::agent::ability::Ability` — that is the *ability* spine a
//! user-facing tool sits on (`name`/`params`/`run(user)`).
//!
//! What this file bases is the layer under the ability: the machinery an ability
//! delegates to. Decision 63 requires one shared base for it, so every type in
//! `crate::tools` inherits `Tool`. v1's tools receive no `User` — the only
//! context they get is the run's `key` and its `origin` (`session.py:58`) — so
//! the context here is `ToolContext`, not a `User`.

use std::fmt;
use std::sync::Arc;

use serde_json::Value;

/// What one tools-layer call runs against. v1 threads these two through its own
/// call stack as loose arguments (`session.py:58 run_verb(key, verb, kwargs,
/// origin)`, `:122 _dispatch(browser, key, verb, kwargs, origin)`,
/// `tools/browser/tabs.py:112 Tab(..., opener, origin)`); v2 binds them once, on the base.
///
/// `key` is the run's id: `crate::agent::mesh::BrowserLane` already asks for the
/// same thing by name (v1 `session.py:66 close_session(transcript_id)`).
#[derive(Clone, Debug, Default)]
pub struct ToolContext {
    pub key: i64,
    /// v1 `tools/browser/tabs.py:69 Tab.origin` — the interactive turn a tab belongs to, or
    /// `None` for a tab the user opened themselves (`tools/browser/tabs.py:155 opener="user"`).
    pub origin: Option<Value>,
}

impl ToolContext {
    #[must_use]
    pub fn for_run(key: i64) -> Self {
        Self { key, origin: None }
    }
}

/// One failure of the tools layer.
///
/// v1 splits these over four exception types and catches them one at a time:
/// `BrowserError` (`cdp.py:143` — "The message is shown to the model"),
/// `PageLoadError` as its subclass (`session.py:52`), bare `RuntimeError` for a
/// failed launch (`cdp.py:296`), `LookupError` for a tab that is gone
/// (`session.py:170`) and `RateLimitException` for an engine that pushed back
/// (`image_search/fetcher.py:67`, `search/fetcher.py:296`, re-raised untouched
/// at `search/fetcher.py:305`).
///
/// The taxonomy survives as `code`, holding v1's exception class name, because
/// the mapping onto a `ToolResult` code at the ability boundary is a lookup
/// rather than a branch, and no behaviour in this layer is chosen by string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolError {
    message: String,
    code: Option<String>,
}

impl ToolError {
    pub const BROWSER: &'static str = "BrowserError";
    pub const PAGE_LOAD: &'static str = "PageLoadError";
    pub const RUNTIME: &'static str = "RuntimeError";
    pub const LOOKUP: &'static str = "LookupError";
    pub const RATE_LIMITED: &'static str = "RateLimitException";

    /// v1 `requests.exceptions.SSLError`, caught only to retry the same request with
    /// verification off (`search/fetcher.py:165-172`).
    pub const SSL: &'static str = "SSLError";

    #[must_use]
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: Some(code.to_string()),
        }
    }

    /// v1 `cdp.py:143` — every page action and CDP command failure.
    #[must_use]
    pub fn browser(message: impl Into<String>) -> Self {
        Self::new(Self::BROWSER, message)
    }

    /// v1 `session.py:52` — "an outcome to report, not a fault": the site a page
    /// was sent to did not load, by the browser's own verdict.
    #[must_use]
    pub fn page_load(message: impl Into<String>) -> Self {
        Self::new(Self::PAGE_LOAD, message)
    }

    /// v1 `cdp.py:296`/`:315` — the chromium process itself could not start or
    /// answer the startup handshake.
    #[must_use]
    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new(Self::RUNTIME, message)
    }

    /// v1 `session.py:170` `LookupError(f"No open tab {tab_id!r}")`.
    #[must_use]
    pub fn lookup(message: impl Into<String>) -> Self {
        Self::new(Self::LOOKUP, message)
    }

    /// v1 `exceptions.py RateLimitException`.
    #[must_use]
    pub fn rate_limited(message: impl Into<String>) -> Self {
        Self::new(Self::RATE_LIMITED, message)
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// v1's `except BrowserError:` — the twelve places in `session.py`/`tabs.py`
    /// that treat a browser failure as an outcome rather than a fault, and
    /// `session.py:351 open`'s `PageLoadError`, which is one of them.
    #[must_use]
    pub fn is_browser(&self) -> bool {
        matches!(
            self.code.as_deref(),
            Some(Self::BROWSER) | Some(Self::PAGE_LOAD)
        )
    }

    /// v1 `search/fetcher.py:165 except requests.exceptions.SSLError:` — the one
    /// failure that is retried rather than recorded.
    #[must_use]
    pub fn is_ssl(&self) -> bool {
        self.code.as_deref() == Some(Self::SSL)
    }

    /// v1 `search/fetcher.py:305 except RateLimitException: raise`.
    #[must_use]
    pub fn is_rate_limited(&self) -> bool {
        self.code.as_deref() == Some(Self::RATE_LIMITED)
    }
}

impl fmt::Display for ToolError {
    /// v1 `cdp.py:143`: the message is what the model is shown, so it is the text.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ToolError {}

/// The shared base of the tools layer.
///
/// `call` is the one non-overridable body, mirroring v1's one `@typing.final`
/// member, `abilities/_ability.py:89-96 get_input_schema` over the abstract
/// `get_parameters` (`:79-82`); a child implements `run` and nothing else. Its body is one line because that is all
/// the tools package genuinely shares — the args-to-result contract. Every other
/// cross-cutting concern in v1 is per-family, and each is ported as the wrapper
/// that family actually has: `search::fetcher::fetch_one` is v1's breaker +
/// rate-gate + request + record chain (`search/fetcher.py:119-223`, the breaker
/// checks at `:41-92` and the gate at `:93-118`), `search::fetcher::fetch_providers`
/// is v1's fan-out where any provider error becomes an empty list (`:224-263`), and
/// `browser::session::dispatch` is v1's envelope wrapper (`session.py:109-121
/// error_envelope/_no_change/_not_loaded`, `:646-664 _envelope`). v1 has no shared
/// wrapper across those three, so Rust does not invent one.
pub trait Tool: Send + Sync {
    #[must_use]
    fn name(&self) -> &'static str;

    fn call(&self, args: &Value, ctx: &ToolContext) -> Result<Value, ToolError> {
        self.run(args, ctx)
    }

    fn run(&self, args: &Value, ctx: &ToolContext) -> Result<Value, ToolError>;
}

/// An open registry of tools: adding one is a new type plus one `add` line
/// (decision 63 idiom 3). v1's equivalent one level up is
/// `backend/abilities/registry.py AbilityRegistry`, ported in W1 as
/// `crate::agent::registry::Registry`; inside the tools package v1 has no
/// registry at all — it imports the module and calls the function by name, and
/// for page verbs it reaches the method with `getattr(session, verb)`
/// (`session.py:141`). A registry is what lets that lookup be a lookup.
#[derive(Default)]
pub struct Tools {
    items: Vec<Arc<dyn Tool>>,
}

impl Tools {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, tool: Arc<dyn Tool>) -> &mut Self {
        self.items.push(tool);
        self
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.items.iter().find(|tool| tool.name() == name)
    }

    #[must_use]
    pub fn names(&self) -> Vec<&'static str> {
        self.items.iter().map(|tool| tool.name()).collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
