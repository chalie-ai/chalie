//! The agent's browser verbs — v1 `backend/tools/browser/session.py` (845).
//!
//! Three layers, ported as three types: the verb tools (v1's 13 one-line classes,
//! `session.py:58-102`), the `PageSession` that owns one run's pages
//! (`session.py:229-846`), and the seams for the page, the process and the live
//! surface — the parts of v1 that live in `services/cdp/page.py` and
//! `browser/cdp.py:219-505` and are not in v2 yet.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value, json};

use crate::tools::base::{Tool, ToolContext, ToolError};
use crate::tools::browser::cdp::CdpTransport;
use crate::tools::browser::pool::{PageLoadError, Pool};
use crate::tools::browser::tabs::{Tab, Tabs, missing_page_error, unknown_tab};

/// v1 `_FIND_LIMIT` (`session.py:31`).
pub const FIND_LIMIT: usize = 10;

/// v1 `_SCROLL_LIMIT` (`session.py:32`).
pub const SCROLL_LIMIT: u32 = 10;

/// v1 `_SECTION_LIMIT` (`session.py:33`).
pub const SECTION_LIMIT: u32 = 40;

/// v1 `_MAX_TEXT` — a page read is a tool result, so it has to stay a readable size
/// (`session.py:34-36`).
pub const MAX_TEXT: usize = 6_000;

/// v1 `_WAIT_AFTER_CLICK` (`session.py:37`).
pub const WAIT_AFTER_CLICK: f64 = 0.6;

/// v1 `_AX_LIMIT` (`session.py:38`).
pub const AX_LIMIT: usize = 120;

/// v1 `_AX_DEPTH` — the whole tree of a real page is thousands of nodes; the first
/// two levels are enough to say what is here (`session.py:39-40`).
pub const AX_DEPTH: u32 = 2;

/// v1 `_MAX_STEPS` (`session.py:41`).
pub const MAX_STEPS: usize = 20;

/// v1 `_PARK` (`session.py:66`): how long a certificate interstitial gets to settle
/// into the document before we call it a wall.
pub const PARK: f64 = 1.5;

/// v1 `_MIN_SETTLE` (`session.py:73`): a site that keeps loading never lets a read
/// through, and a page that is already done does not need polling.
pub const MIN_SETTLE: f64 = 0.15;

/// v1 `_MAX_SETTLE` (`session.py:74`).
pub const MAX_SETTLE: f64 = 2.0;

/// v1 `_PAST_REFUSAL` (`session.py:49`): we waited longer than Chrome's own grace,
/// the document is complete and this is what the site chose to show.
pub const PAST_REFUSAL: f64 = 6.0;

// ---------------------------------------------------------------------------
// Seams. v1's page half is `PageDriver` (`backend/services/cdp/page.py`) and its
// process half is `Browser` (`backend/tools/browser/cdp.py:219-221`). Neither exists
// in v2 yet: starting Chromium, the CDP transport and the live surface belong
// to the Chromium/CDP lane (decisions 55-56). No wave owns it — W4 is
// `capabilities/`. Everything above these seams is ported for real; nothing below
// them is faked.
// ---------------------------------------------------------------------------

/// The page: v1's `PageDriver` plus the DOM probes v1 issued through `_evaluate`
/// (`session.py:619-641`). The JS for each probe is ported below as the `*_JS`
/// constants, so whoever implements this seam sends them unchanged rather than
/// inventing their own extraction.
pub trait PageBridge: Send + Sync {
    /// v1 `_live_tab`/`_adopt` (`session.py:158-166`): the pages one run holds.
    fn tab(&self, key: i64, tab_id: &str) -> Option<Arc<Tab>>;

    fn current_tab(&self, key: i64) -> Option<Arc<Tab>>;

    fn page_ids(&self, key: i64) -> Vec<String>;

    fn adopt(&self, key: i64, tab: &Arc<Tab>);

    /// v1 `_close_popups` (`session.py:284-305`).
    fn close_popups(&self, key: i64);

    /// v1 `_close_target` (`session.py:306-312`).
    fn close_page(&self, tab_id: &str) -> Result<(), ToolError>;

    /// v1 `_navigate_tab`'s `Page.navigate` (`session.py:91-94`).
    fn navigate(&self, url: &str) -> Result<Value, ToolError>;

    /// v1 `_commit` (`session.py:476-478`): wait for the load event, snapshot the
    /// page, and the state that is compared for "did this click change anything".
    fn wait_load(&self);

    fn commit_state(&self) -> Value;

    /// v1 `_pump` (`session.py:447-475`): drain what the transport queued.
    fn pump(&self);

    /// v1 `_wait` (`session.py:479-489`): poll the commit state until the document
    /// settles, or until the budget runs out.
    fn wait_settled(&self, before: &Value, min: f64, max: f64) -> bool;

    /// v1's section read — `_SECTION_JS` (`session.py:801-814`).
    fn section_headings(&self) -> Result<Vec<Value>, ToolError>;

    /// v1 `_by_role`/`_by_query` (`session.py:580-594`) — `_QUERY_JS`, `_FIND_JS`.
    fn locate(&self, needle: &str, role: &str) -> Result<Vec<Value>, ToolError>;

    /// v1 `_act` (`session.py:603-618`) — `_CLICK_JS`.
    fn act(&self, node: Option<&Value>) -> Result<(), ToolError>;

    /// v1 `_call` (`session.py:636-641`) — one plan of `_FILL_JS`/`_SELECT_JS` ops.
    fn run_plan(&self, plan: &[Value], node: Option<&Value>) -> Result<(), ToolError>;

    /// v1 `_style` (`session.py:713-745`) — `_COMPUTED_STYLE_JS`.
    fn style(&self, op: &Value) -> Result<Value, ToolError>;

    /// v1 `_grab` (`session.py:746-790`) — `Page.captureScreenshot`.
    fn screenshot(&self, kind: &str) -> Result<String, ToolError>;

    /// v1 `_history_tab` (`session.py:95-98`) — `Page.navigateToHistoryEntry`.
    fn history(&self, direction: &str) -> Result<(), ToolError>;

    /// v1 `PageSession.scroll` (`session.py:401-411`).
    fn scroll_view(&self, direction: &str, steps: u32) -> Result<ScrollView, ToolError>;

    /// v1 `_title`/`_body_text`/`_read_view`'s probes (`session.py:549-551`).
    fn title(&self) -> Result<String, ToolError>;

    fn text(&self) -> Result<String, ToolError>;

    fn ax_tree(&self, depth: u32) -> Result<Value, ToolError>;
}

/// The process: v1's `Browser` (`cdp.py:219-221`) as the transport, plus the two
/// process-level facts the pool and the launch failure message need.
pub trait BrowserCore: CdpTransport + Send + Sync {
    /// v1 `Browser._exited_within`/the liveness poll (`cdp.py:399-411`).
    fn alive(&self) -> bool;

    /// v1 `Browser._stderr_tail` (`cdp.py:28`, `cdp.py:484-492`) — the last
    /// `_STDERR_TAIL` bytes of the child, kept for the launch failure message.
    fn stderr_tail(&self) -> String;
}

/// The surface: v1's `connections.send_to_session` and `_send_changed` calls. The
/// message half is `crate::agent::writer::AgentEventWriter` (W2); the WebSocket half
/// is the W2 broadcasting seam, which is not my file to edit — so it is declared here
/// (fork 25).
pub trait ViewSurface: Send + Sync {
    /// v1 `_send_changed` (`tools/browser/tabs.py:368-376`) — the tab strip for one chat message.
    fn send_tabs_changed(&self, message_id: &str, kind: &str, tab: &Value, tabs: &[Value]);

    /// v1 `connections.send_to_session` — the browser frame/dialog/quit channel.
    fn send_to_session(&self, session_key: &str, kind: &str, payload: &Value);
}

/// What a locator meant, resolved to at most one node — v1's `_Target` NamedTuple
/// (`session.py:132-133`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    ById,
    Role,
    Query,
}

#[derive(Debug, Clone)]
pub struct Target {
    pub kind: TargetKind,
    pub value: String,
    pub total: usize,
    pub node: Option<Value>,
}

impl Target {
    pub fn new(kind: TargetKind, value: &str, total: usize, node: Option<Value>) -> Self {
        Target {
            kind,
            value: value.into(),
            total,
            node,
        }
    }
}

/// v1 `PageSession.scroll`'s return (`session.py:401-411`).
#[derive(Debug, Clone, Default)]
pub struct ScrollView {
    pub at_top: bool,
    pub at_bottom: bool,
    pub scroll_y: f64,
    pub scroll_height: f64,
}

// ---------------------------------------------------------------------------
// Envelopes. A browser tool never raises into the agent: v1 catches and returns a
// dict (`_error_envelope` `session.py:109-112`, `_not_loaded` `:2160-2168`,
// `_no_change` `:2170-2172`). The three shapes are chosen from a table over the
// exception class name, not from an if-chain — the shape fork 19 established.
// ---------------------------------------------------------------------------

type EnvelopeBuilder = fn(Option<&Arc<Tab>>, &str) -> Value;

/// v1 `except PageLoadError`: keep the page, so the caller can see where it ended up.
fn page_envelope(tab: Option<&Arc<Tab>>, message: &str) -> Value {
    let mut envelope = Map::new();
    if let Some(tab) = tab {
        envelope.insert("page".into(), tab.info().to_json());
    }
    envelope.insert("error".into(), json!(message));
    Value::Object(envelope)
}

/// v1 `except LookupError`: the page is gone and there is nothing to describe.
fn gone_envelope(_tab: Option<&Arc<Tab>>, _message: &str) -> Value {
    let mut envelope = Map::new();
    envelope.insert(
        "error".into(),
        json!("That page is closed. Open a new one."),
    );
    Value::Object(envelope)
}

/// v1 `except Exception`: a bare failure, still with the page where it happened.
fn failure_envelope(tab: Option<&Arc<Tab>>, message: &str) -> Value {
    let mut envelope = Map::new();
    if let Some(tab) = tab {
        envelope.insert("page".into(), tab.info().to_json());
    }
    envelope.insert(
        "error".into(),
        json!(format!("Browser action failed: {message}")),
    );
    Value::Object(envelope)
}

const ENVELOPES: &[(&str, EnvelopeBuilder)] = &[
    (ToolError::PAGE_LOAD, page_envelope),
    (ToolError::LOOKUP, gone_envelope),
    (ToolError::BROWSER, failure_envelope),
    (ToolError::RUNTIME, failure_envelope),
];

pub fn error_envelope(tab: Option<&Arc<Tab>>, error: &ToolError) -> Value {
    let code = error.code().unwrap_or("").to_string();
    let build: EnvelopeBuilder = ENVELOPES
        .iter()
        .find(|(name, _)| *name == code)
        .map_or(failure_envelope as EnvelopeBuilder, |(_, build)| *build);
    build(tab, error.message())
}

/// v1 `_not_loaded` (`session.py:117-121`).
pub fn not_loaded(tab: &Tab, page: &PageLoadError) -> Value {
    let mut envelope = Map::new();
    envelope.insert("page".into(), tab.info().to_json());
    envelope.insert(
        "error".into(),
        json!(format!("{}: {}", page.url, page.error)),
    );
    Value::Object(envelope)
}

/// v1 `_no_change` (`session.py:113-116`).
pub fn no_change(tab: &Tab, error: &str) -> Value {
    let mut envelope = Map::new();
    envelope.insert("page".into(), tab.info().to_json());
    envelope.insert("error".into(), json!(error));
    Value::Object(envelope)
}

/// v1 `_dispatch`'s success envelope (`session.py:122-143`).
fn envelope(tab: &Tab, action: &str, tab_id: &str, payload: Value) -> Value {
    let mut out = match payload {
        Value::Object(map) => map,
        other => {
            let mut map = Map::new();
            map.insert("result".into(), other);
            map
        }
    };
    out.insert("tab_id".into(), json!(tab_id));
    out.insert("action".into(), json!(action));
    out.insert("page".into(), tab.info().to_json());
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// The verbs. v1 has one entry function per call shape (`session.py:58-102`) and
// reaches the method by verb name, `getattr(session, verb)` (`_dispatch`, `:136`). Rust
// keeps one type and one table row per verb: a new verb is one row, the registry
// stays `Arc<dyn Tool>` (decision 63 idiom 3), and whether a verb needs a page is
// data on the row rather than a chain of `if verb == ..` guards.
// ---------------------------------------------------------------------------

type VerbHandler =
    fn(&mut PageSession, Option<&Arc<Tab>>, &Map<String, Value>) -> Result<Value, ToolError>;

/// One row of v1's `_VERB` table.
pub struct Verb {
    /// The published tool name, e.g. `browser_read`. v1 spells the names on the
    /// ability (`abilities/browser.py:38-66`), not in the tools package (fork 27).
    pub tool: &'static str,
    /// The verb passed to `_dispatch` (`session.py:122-143`).
    pub verb: &'static str,
    /// v1's guards in `_dispatch` (`session.py:122-135`): `open`, `close` and `list_tabs` work
    /// without a page; everything else needs one.
    pub needs_tab: bool,
    pub handler: VerbHandler,
}

/// The verb rows: v1's `getattr(session, verb)` (`session.py:136`) as data.
const VERBS: &[Verb] = &[
    Verb {
        tool: "browser_read",
        verb: "read",
        needs_tab: true,
        handler: |session, _tab, args| {
            session.read(
                args.get("max")
                    .and_then(Value::as_u64)
                    .map(|max| max as usize),
            )
        },
    },
    Verb {
        tool: "browser_find",
        verb: "find",
        needs_tab: true,
        handler: |session, _tab, args| session.find(text(args, "query")),
    },
    Verb {
        tool: "browser_click",
        verb: "click",
        needs_tab: true,
        handler: |session, _tab, args| {
            session.click(
                text(args, "target"),
                args.get("index")
                    .and_then(Value::as_u64)
                    .map(|max| max as usize),
            )
        },
    },
    Verb {
        tool: "browser_fill",
        verb: "fill",
        needs_tab: true,
        handler: |session, _tab, args| {
            session.fill(
                text(args, "target"),
                text(args, "value"),
                args.get("submit").and_then(Value::as_bool).unwrap_or(false),
            )
        },
    },
    Verb {
        tool: "browser_select",
        verb: "select",
        needs_tab: true,
        handler: |session, _tab, args| session.select(text(args, "target"), text(args, "option")),
    },
    Verb {
        tool: "browser_scroll",
        verb: "scroll",
        needs_tab: true,
        handler: |session, _tab, args| {
            session.scroll(
                text(args, "direction"),
                args.get("steps")
                    .and_then(Value::as_u64)
                    .map(|steps| steps as u32),
            )
        },
    },
    Verb {
        tool: "browser_back",
        verb: "back",
        needs_tab: true,
        handler: |session, _tab, _args| session.history("back"),
    },
    Verb {
        tool: "browser_forward",
        verb: "forward",
        needs_tab: true,
        handler: |session, _tab, _args| session.history("forward"),
    },
    Verb {
        tool: "browser_style",
        verb: "style",
        needs_tab: true,
        handler: |session, _tab, args| {
            session.style(text(args, "target"), strings(args, "properties"))
        },
    },
    Verb {
        tool: "browser_proceed",
        verb: "proceed",
        needs_tab: true,
        handler: |session, _tab, _args| session.proceed(),
    },
    Verb {
        tool: "browser_grab",
        verb: "grab",
        needs_tab: true,
        handler: |session, _tab, args| {
            session.grab(
                args.get("full_page")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            )
        },
    },
    Verb {
        tool: "browser_navigate",
        verb: "navigate",
        needs_tab: true,
        handler: |session, tab, args| session.navigate_tab(tab, text(args, "url")),
    },
    Verb {
        tool: "browser_open",
        verb: "open",
        needs_tab: false,
        handler: |session, _tab, args| session.open_tab(args.get("url").and_then(Value::as_str)),
    },
    Verb {
        tool: "browser_close",
        verb: "close",
        needs_tab: false,
        handler: |session, tab, args| {
            let target = args
                .get("target_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let tab_id = tab.map_or_else(|| target, |tab| tab.tab_id.as_str());
            session.close_tab(tab_id)
        },
    },
    Verb {
        tool: "browser_list_tabs",
        verb: "list_tabs",
        needs_tab: false,
        handler: |session, _tab, _args| session.list_tabs(),
    },
];

/// v1 `_dispatch` (`session.py:122-143`): resolve the page, find the verb, run it,
/// envelope it. Every failure becomes v1's error dict — this never returns `Err`.
pub fn dispatch(session: &mut PageSession, row: &Verb, args: &Value) -> Value {
    let kwargs = match args {
        Value::Object(map) => {
            let mut copy = map.clone();
            copy.remove("tab_id");
            copy
        }
        _ => Map::new(),
    };
    let tab_id = args.get("tab_id").and_then(Value::as_str).unwrap_or("");
    let key = session.key;

    // v1's guards (`_dispatch`, `session.py:126-135`), expressed as data on the row.
    let tab = match session.bridge.tab(key, tab_id) {
        Some(tab) => Some(tab),
        None if row.needs_tab => return error_envelope(None, &unknown_tab(tab_id)),
        None => None,
    };
    let page = tab.as_ref();
    if row.needs_tab && page.is_none() {
        return error_envelope(None, &missing_page_error());
    }

    match (row.handler)(session, page, &kwargs) {
        Ok(payload) => match page {
            Some(tab) => envelope(tab, row.verb, tab_id, payload),
            None => payload,
        },
        Err(error) => error_envelope(page, &error),
    }
}

/// The seam that owns each run's `PageSession`. v1 injects the session into each tool
/// object when the ability is built (`abilities/browser.py:169-181`); v2 has no container for
/// it yet, so this is what is missing — the Chromium/CDP lane, with the pool and the
/// tab registry.
pub trait PageSessions: Send + Sync {
    fn acquire(&self, ctx: &ToolContext) -> Result<Box<PageSession>, ToolError>;
}

/// One page verb tool: v1's 13 classes collapsed onto the shared `_dispatch` body.
pub struct BrowserVerb {
    row: &'static Verb,
    sessions: Arc<dyn PageSessions>,
}

impl BrowserVerb {
    pub fn new(row: &'static Verb, sessions: Arc<dyn PageSessions>) -> Self {
        BrowserVerb { row, sessions }
    }

    /// Every verb row, in v1's own call order (`session.py:58-102`).
    #[must_use]
    pub fn all(sessions: Arc<dyn PageSessions>) -> Vec<Arc<dyn Tool>> {
        VERBS
            .iter()
            .map(|row| Arc::new(BrowserVerb::new(row, sessions.clone())) as Arc<dyn Tool>)
            .collect()
    }
}

impl Tool for BrowserVerb {
    fn name(&self) -> &'static str {
        self.row.tool
    }

    /// v1 `run_verb` (`session.py:58-65`): every verb call is one `_dispatch`.
    fn run(&self, args: &Value, ctx: &ToolContext) -> Result<Value, ToolError> {
        let mut session = self.sessions.acquire(ctx)?;
        Ok(dispatch(&mut session, self.row, args))
    }
}

// ---------------------------------------------------------------------------
// The page session: v1's `PageSession` (`session.py:229-230`). One per run; it owns
// the pages opened during that run, the settle loop and the certificate wall.
// ---------------------------------------------------------------------------

/// One browser turn: the pages opened during it and the rules for acting on them.
pub struct PageSession {
    pub key: i64,
    pub pool: Arc<dyn Pool>,
    pub tabs: Arc<dyn Tabs>,
    pub bridge: Arc<dyn PageBridge>,
    pub surface: Arc<dyn ViewSurface>,
    pub origin: Option<Value>,
    pub browser_closed: Arc<AtomicBool>,
}

impl PageSession {
    /// v1 `__init__` (`session.py:234-270`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        key: i64,
        pool: Arc<dyn Pool>,
        tabs: Arc<dyn Tabs>,
        bridge: Arc<dyn PageBridge>,
        surface: Arc<dyn ViewSurface>,
        origin: Option<Value>,
        browser_closed: Arc<AtomicBool>,
    ) -> Self {
        PageSession {
            key,
            pool,
            tabs,
            bridge,
            surface,
            origin,
            browser_closed,
        }
    }

    /// v1 `alive` (`session.py:271-274`).
    pub fn alive(&self) -> bool {
        !self.browser_closed.load(Ordering::SeqCst)
    }

    /// v1 `close` (`session.py:275-283`).
    pub fn close(&mut self) {
        self.bridge.close_popups(self.key);
        for id in self.bridge.page_ids(self.key) {
            let _ = self.bridge.close_page(&id);
        }
        if !self.tabs.busy() {
            self.pool.close_idle();
        }
    }

    /// v1 `read` (`session.py:382-463`): the whole point — the page as text.
    pub fn read(&mut self, max: Option<usize>) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let (body, kind) = self.view();
        if body.trim().is_empty() {
            // v1's empty verdict (`session.py:829-833`).
            return Err(ToolError::page_load("The page had no readable content."));
        }
        let mut out = Map::new();
        out.insert("url".into(), json!(self.url(&tab)));
        out.insert("title".into(), json!(self.title(&tab)));
        out.insert("kind".into(), json!(kind));
        out.insert("text".into(), json!(cap(&body, max.unwrap_or(MAX_TEXT))));
        out.insert("sections".into(), json!(self.sections()));
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `find` (`session.py:355-360`).
    pub fn find(&mut self, needle: &str) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let rows = self.candidates(&tab, needle, "any")?;
        let mut out = Map::new();
        out.insert("query".into(), json!(needle));
        out.insert("found".into(), json!(rows.len().min(FIND_LIMIT)));
        out.insert(
            "matches".into(),
            json!(rows.into_iter().take(FIND_LIMIT).collect::<Vec<_>>()),
        );
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `click` (`session.py:361-381`).
    pub fn click(&mut self, locator: &str, index: Option<usize>) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let target = self.locate(&tab, locator, index.unwrap_or(1))?;
        self.bridge.pump();
        let before = self.bridge.commit_state();
        self.bridge.act(target.node.as_ref())?;
        // v1 `await asyncio.sleep(_WAIT_AFTER_CLICK)` then `_settle()`
        // (`session.py:540-545`): v1 awaits a timer here; this seam is sync until the
        // Chromium/CDP lane lands, so
        // seam is sync until then, so the settle does the waiting (fork 20).
        self.settle();
        let changed = self.changed(&before);
        let mut out = Map::new();
        out.insert("clicked".into(), describe(&target));
        out.insert("changed".into(), json!(changed));
        if !changed {
            // v1: a click that changes nothing is still a click that worked.
            out.insert("tab".into(), tab.describe());
            return Ok(Value::Object(out));
        }
        let (body, _) = self.view();
        out.insert("title".into(), json!(self.title(&tab)));
        out.insert("url".into(), json!(self.url(&tab)));
        out.insert("text".into(), json!(cap(&body, MAX_TEXT)));
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `fill` (`session.py:382-391`).
    pub fn fill(&mut self, locator: &str, value: &str, submit: bool) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let target = self.locate(&tab, locator, 1)?;
        let mut plan = vec![Value::Object(fill_op(&target, value))];
        if submit {
            plan.push(json!({"submit": true}));
        }
        self.bridge.run_plan(&plan, target.node.as_ref())?;
        self.settle();
        let mut out = Map::new();
        out.insert("filled".into(), describe(&target));
        out.insert("submitted".into(), json!(submit));
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `select` (`session.py:392-400`).
    pub fn select(&mut self, locator: &str, option: &str) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let target = self.locate(&tab, locator, 1)?;
        self.bridge
            .run_plan(&[select_op(&target, option)], target.node.as_ref())?;
        let mut out = Map::new();
        out.insert("selected".into(), describe(&target));
        out.insert("option".into(), json!(option));
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `scroll` (`session.py:401-411`).
    pub fn scroll(&mut self, direction: &str, steps: Option<u32>) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let steps = steps.unwrap_or(SCROLL_LIMIT).min(SCROLL_LIMIT);
        let view = self.bridge.scroll_view(direction, steps)?;
        let mut out = Map::new();
        out.insert("scrolled".into(), json!(direction));
        out.insert("steps".into(), json!(steps));
        out.insert("at_top".into(), json!(view.at_top));
        out.insert("at_bottom".into(), json!(view.at_bottom));
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `back`/`forward` (`session.py:412-429`).
    pub fn history(&mut self, direction: &str) -> Result<Value, ToolError> {
        let tab = self.current()?;
        self.bridge.history(direction)?;
        self.settle();
        let mut out = Map::new();
        out.insert("navigated".into(), json!(direction));
        out.insert("url".into(), json!(self.url(&tab)));
        out.insert("title".into(), json!(self.title(&tab)));
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `style` (`session.py:430-435`).
    pub fn style(&mut self, locator: &str, properties: Vec<String>) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let target = self.locate(&tab, locator, 1)?;
        let mut op = json!({"script": COMPUTED_STYLE_JS, "properties": properties});
        if let Some(node) = target
            .node
            .as_ref()
            .and_then(|node| node.get("nodeId"))
            .and_then(Value::as_u64)
        {
            op["nodeId"] = json!(node);
        }
        let mut out = Map::new();
        out.insert("element".into(), describe(&target));
        out.insert("style".into(), self.bridge.style(&op)?);
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `grab` (`session.py:436-446`).
    pub fn grab(&mut self, full_page: bool) -> Result<Value, ToolError> {
        let tab = self.current()?;
        let mut out = Map::new();
        out.insert(
            "screenshot".into(),
            json!(
                self.bridge
                    .screenshot(if full_page { "full" } else { "viewport" })?
            ),
        );
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `proceed` (`session.py:791-825`): walk through Chrome's certificate wall.
    pub fn proceed(&mut self) -> Result<Value, ToolError> {
        let tab = self.current()?;
        tab.unblock_cert()?;
        self.settle();
        let mut out = Map::new();
        out.insert("proceeded".into(), json!(true));
        out.insert("url".into(), json!(self.url(&tab)));
        out.insert("tab".into(), tab.describe());
        Ok(Value::Object(out))
    }

    /// v1 `close_tab`/`close_session` (`session.py:87-90`, `:1919-1953`): one page
    /// if we have one, the whole run if we do not.
    pub fn close_tab(&mut self, tab_id: &str) -> Result<Value, ToolError> {
        let mut out = Map::new();
        if tab_id.is_empty() {
            self.close();
            out.insert("closed".into(), json!("session"));
        } else {
            self.bridge.close_page(tab_id)?;
            if !self.tabs.busy() {
                self.pool.close_idle();
            }
            out.insert("closed".into(), json!(tab_id));
        }
        out.insert("pages".into(), json!(self.pages()));
        Ok(Value::Object(out))
    }

    /// v1 `open_tab` (`session.py:82-86`).
    pub fn open_tab(&mut self, url: Option<&str>) -> Result<Value, ToolError> {
        let tab = self.open(url)?;
        let mut out = Map::new();
        out.insert("opened".into(), json!(self.url(&tab)));
        out.insert("tab".into(), tab.describe());
        out.insert("pages".into(), json!(self.pages()));
        Ok(Value::Object(out))
    }

    /// v1 `list_tabs` (`session.py:202-220`).
    pub fn list_tabs(&mut self) -> Result<Value, ToolError> {
        let mut out = Map::new();
        out.insert("tabs".into(), json!(self.pages()));
        Ok(Value::Object(out))
    }

    /// v1 `navigate_tab` (`session.py:91-94`).
    pub fn navigate_tab(&mut self, tab: Option<&Arc<Tab>>, url: &str) -> Result<Value, ToolError> {
        let tab = tab.ok_or_else(missing_page_error)?;
        match self.navigate(tab, url, true) {
            Ok(()) => {
                let mut out = Map::new();
                out.insert("navigated".into(), json!(url));
                out.insert("url".into(), json!(self.url(tab)));
                out.insert("title".into(), json!(self.title(tab)));
                Ok(Value::Object(out))
            }
            Err(page) => Err(ToolError::page_load(format!(
                "{}: {}",
                page.url, page.error
            ))),
        }
    }

    /// v1 `_open` (`session.py:354-381`): take the pooled browser, then a page.
    pub fn open(&mut self, url: Option<&str>) -> Result<Arc<Tab>, ToolError> {
        let tab = Arc::new(self.pool.lease()?);
        self.bridge.adopt(self.key, &tab);
        self.navigate(&tab, url.unwrap_or("about:blank"), true)
            .map_err(|page| ToolError::page_load(format!("{}: {}", page.url, page.error)))?;
        Ok(tab)
    }

    /// v1 `_navigate_tab` (`session.py:178-183`) then `_settle` (`session.py:178-183`):
    /// send `Page.navigate`, wait for the load, and a page the browser says did not
    /// load becomes `PageLoadError` (`session.py:52-55`). v1 has no abort/download
    /// special case, so neither does this (fork 28).
    pub fn navigate(
        &self,
        tab: &Arc<Tab>,
        url: &str,
        pump_first: bool,
    ) -> Result<(), PageLoadError> {
        if pump_first {
            self.bridge.pump();
        }
        self.bridge
            .navigate(url)
            .map(|_| ())
            .map_err(|error| PageLoadError::new(url, error.message()))
            .inspect(|_| {
                self.settle();
                let _ = tab;
            })
    }

    /// v1 `_settle` (`session.py:490-493`) over `_commit`/`_wait` (`session.py:476-489`):
    /// wait for the load event, then poll the commit state — first with the refusal
    /// budget (`_PAST_REFUSAL`), then with the ordinary one (`_MAX_SETTLE`).
    fn settle(&self) -> bool {
        self.bridge.wait_load();
        let before = self.bridge.commit_state();
        self.bridge.wait_settled(&before, MIN_SETTLE, PAST_REFUSAL)
            || self.bridge.wait_settled(&before, MIN_SETTLE, MAX_SETTLE)
    }

    /// v1 `_changed` (`session.py:501-530`).
    fn changed(&self, before: &Value) -> bool {
        self.bridge.commit_state() != *before
    }

    /// v1 `_read_view`'s choice of reader (`session.py:531-545`): the a11y tree, and
    /// `innerText` only when the tree says nothing. A table over the two readers.
    fn view(&self) -> (String, &'static str) {
        let readers: [(&'static str, PageText); 2] =
            [("accessibility", ax_text), ("text", plain_text)];
        readers
            .iter()
            .map(|(kind, read)| (read(&*self.bridge), *kind))
            .find(|(body, _)| !body.trim().is_empty())
            .unwrap_or_else(|| (String::new(), "text"))
    }

    /// v1 `_SECTION_JS` (`session.py:801-814`).
    fn sections(&self) -> Vec<Value> {
        let mut rows = self.bridge.section_headings().unwrap_or_default();
        rows.truncate(SECTION_LIMIT as usize);
        rows
    }

    /// v1 `_locate` (`session.py:552-579`): an `id:` locator is exact, anything else
    /// is a text search, and only one node survives.
    fn locate(&self, tab: &Arc<Tab>, locator: &str, index: usize) -> Result<Target, ToolError> {
        let (kind, value) = locator
            .strip_prefix("id:")
            .map_or((TargetKind::Query, locator), |id| (TargetKind::ById, id));
        let role = if kind == TargetKind::ById {
            "id"
        } else {
            "any"
        };
        let candidates = self.candidates(tab, value, role)?;
        let total = candidates.len();
        let node = candidates.into_iter().nth(index.saturating_sub(1));
        Ok(Target::new(kind, value, total, node))
    }

    fn candidates(
        &self,
        _tab: &Arc<Tab>,
        needle: &str,
        role: &str,
    ) -> Result<Vec<Value>, ToolError> {
        self.bridge.locate(needle, role)
    }

    fn current(&self) -> Result<Arc<Tab>, ToolError> {
        self.bridge
            .current_tab(self.key)
            .ok_or_else(missing_page_error)
    }

    fn pages(&self) -> Vec<Value> {
        self.tabs
            .listing()
            .iter()
            .map(|tab| tab.describe())
            .collect()
    }

    fn url(&self, tab: &Arc<Tab>) -> String {
        let cached = tab.info();
        if !cached.url.is_empty() {
            return cached.url;
        }
        // v1 refreshes the page info lazily (`tools/browser/tabs.py:298-303`).
        tab.refresh();
        tab.info().url
    }

    fn title(&self, tab: &Arc<Tab>) -> String {
        self.bridge.title().unwrap_or_else(|_| tab.info().title)
    }
}

/// One of v1's two page readers (`_read_view` `session.py:531-545`, `_changed`
/// fallback is a table rather than an if-chain.
type PageText = fn(&dyn PageBridge) -> String;

/// v1's a11y read (`_changed`, `session.py:501-530`).
fn ax_text(bridge: &dyn PageBridge) -> String {
    flatten_ax(&bridge.ax_tree(AX_DEPTH).unwrap_or(Value::Null))
}

/// v1's `document.body.innerText` read (`session.py:835-839`).
fn plain_text(bridge: &dyn PageBridge) -> String {
    bridge.text().unwrap_or_default()
}

/// v1's `_fill`/`_select` op builders (`session.py:392-400`).
fn fill_op(target: &Target, value: &str) -> Map<String, Value> {
    let mut op = Map::new();
    op.insert("fill".into(), json!(value));
    op.insert("node".into(), target.node.clone().unwrap_or(Value::Null));
    op
}

fn select_op(target: &Target, option: &str) -> Value {
    json!({"select": option, "node": target.node.clone().unwrap_or(Value::Null)})
}

/// v1's description of a located element (`_ax_name`, `session.py:223-228`).
fn describe(target: &Target) -> Value {
    json!({"query": target.value, "matches": target.total})
}

/// v1's a11y tree as lines (`_changed`, `session.py:501-530`).
fn flatten_ax(tree: &Value) -> String {
    let mut lines = Vec::new();
    ax_lines(tree, 0, &mut lines);
    lines.join("\n")
}

fn ax_lines(node: &Value, depth: usize, out: &mut Vec<String>) {
    let role = node.get("role").and_then(Value::as_str).unwrap_or("");
    let name = node.get("name").and_then(Value::as_str).unwrap_or("");
    if !name.is_empty() {
        out.push(format!("{}{role}: {name}", "  ".repeat(depth)));
    }
    let children = node
        .get("childNodes")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    if let Value::Array(children) = children {
        for child in children {
            ax_lines(&child, depth + 1, out);
        }
    }
}

/// v1's `[:max]` folds (`session.py:456`, `session.py:352-354`).
fn cap(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let mut kept: String = chars[..max].iter().collect();
    kept.push('…');
    kept
}

fn text<'a>(args: &'a Map<String, Value>, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

fn strings(args: &Map<String, Value>, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The injected page scripts. v1 keeps them as module constants and sends them as
// `Runtime.callFunctionOn` declarations (`session.py:136-277`); the `PageBridge`
// implementation sends them unchanged, because the extraction rules the agent depends
// on live inside them.
// ---------------------------------------------------------------------------

/// v1 `_STATUS_JS` (`session.py:665`).
pub const STATUS_JS: &str = r#"(() => ({
  ready: document.readyState,
  loading: (document.readyState || '') !== 'complete',
  title: document.title || '',
  url: location.href
}))"#;

/// v1 `_QUERY_JS` (`session.py:667-719`).
pub const QUERY_JS: &str = r#"(q) => Array.from(document.querySelectorAll(q))"#;

/// v1 `_CHECKS_JS` (`session.py:720-726`).
pub const CHECKS_JS: &str = r#"(ids) => ids.map((id) => {
  const node = document.getElementById(id);
  return node ? {id, checked: !!node.checked, disabled: !!node.disabled} : {id, missing: true};
})"#;

/// v1 `_CLICK_JS` (`session.py:727-752`).
pub const CLICK_JS: &str = r#"(el) => {
  el.scrollIntoView({block: 'center', inline: 'center'});
  el.focus && el.focus();
  el.click();
  return true;
}"#;

/// v1 `_FILL_JS` (`session.py:753-785`).
pub const FILL_JS: &str = r#"(el, value) => {
  el.scrollIntoView({block: 'center'});
  el.focus && el.focus();
  const proto = el.tagName === 'SELECT'
    ? HTMLSelectElement.prototype
    : (el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype);
  const setter = Object.getOwnPropertyDescriptor(proto, 'value');
  setter && setter.set.call(el, value);
  el.dispatchEvent(new Event('input', {bubbles: true}));
  el.dispatchEvent(new Event('change', {bubbles: true}));
  return true;
}"#;

/// v1 `_SELECT_JS` (`session.py:786-800`).
pub const SELECT_JS: &str = r#"(el, wanted) => {
  const options = Array.from(el.options || []);
  const hit = options.find((o) => o.value === wanted || (o.textContent || '').trim() === wanted);
  if (!hit) return {error: 'no such option', options: options.map((o) => o.value || (o.textContent || '').trim())};
  el.value = hit.value;
  el.dispatchEvent(new Event('input', {bubbles: true}));
  el.dispatchEvent(new Event('change', {bubbles: true}));
  return {ok: true, value: hit.value};
}"#;

/// v1 `_SECTION_JS` (`session.py:801-814`): the headings, in document order.
pub const SECTION_JS: &str = r#"() => {
  const out = [];
  for (const el of document.querySelectorAll('h1, h2, h3')) {
    const text = (el.textContent || '').replace(/\s+/g, ' ').trim();
    if (!text) continue;
    out.push({level: Number(el.tagName.slice(1)), text});
    if (out.length >= 40) break;
  }
  return out;
}"#;

/// v1 `_FIND_JS` (`session.py:815-837`): the page's own list of what is on it —
/// labels, placeholders, hrefs, headings, and the accessible name.
pub const FIND_JS: &str = r#"() => {
  const seen = new Set();
  const out = [];
  const push = (el, kind, text) => {
    text = (text || '').replace(/\s+/g, ' ').trim();
    if (!text || seen.has(kind + '|' + text)) return;
    seen.add(kind + '|' + text);
    out.push({kind, text, tag: el.tagName.toLowerCase()});
  };
  for (const el of document.querySelectorAll('a, button, [role], input, select, textarea, label, h1, h2, h3')) {
    const role = el.getAttribute('role') || '';
    const tag = el.tagName.toLowerCase();
    const label = el.getAttribute('aria-label') || el.getAttribute('title')
      || el.getAttribute('placeholder') || el.getAttribute('alt') || '';
    push(el, role || tag, label || el.textContent || '');
    const href = el.getAttribute('href');
    if (href) push(el, 'href', href);
  }
  return out;
}"#;

/// v1 `_COMPUTED_STYLE_JS` (`session.py:838-846`).
pub const COMPUTED_STYLE_JS: &str = r#"(el, names) => {
  const cs = getComputedStyle(el);
  const out = {};
  for (const name of names) out[name] = cs.getPropertyValue(name);
  return out;
}"#;
