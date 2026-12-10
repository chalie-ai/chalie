//! UniFi console REST — v1 `capabilities/ubiquiti_capability/unifi_rest_handler.py`
//! (371 lines at tip `8e038a95`).
//!
//! v1's split is kept: this file is the console client — sign-in, the 2FA wait, the
//! one request helper with its 401 retry, and the twelve public calls the tools read.
//! Where the session *lives* stays with the capability, which is why the client reaches
//! it through [`SessionStore`] rather than holding it (v1 says so in its own docstring:
//! "The caller (UbiquitiCapability) owns where the session is stored", `:8`).
//!
//! A sign-in or call that cannot go answers with one fixed sentence, exactly as v1's
//! `UnifiCallFailed` did (`exceptions.py`): the text is the whole payload, so the model
//! reads the same six lines it read in v1. The 2FA code and the half-made sign-in cookie
//! stay in locals — never logged, stored, or returned (`:9-11`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, TryLockError};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::capabilities::ports::{
    HttpFetch, HttpReply, HttpRequest, Method, PromptedCode, TransportKind,
};

/// v1 `_TIMEOUT` (`:33`) — one timeout for the sign-in and every console call.
pub const REST_TIMEOUT: Duration = Duration::from_secs(15);
/// v1 `_POLL_SECONDS` (`:36`) — the gap between attempts to take the sign-in lock and
/// between polls of the code ask. The ask's own poll sits behind `PromptedCode`.
const SIGN_IN_POLL: Duration = Duration::from_millis(250);
/// v1 `_MFA_REQUIRED` (`:34`): what a console answers a UI.com account with 2FA on.
const MFA_REQUIRED: u16 = 499;
/// v1 `_LOGIN_PATH` (`:35`).
const LOGIN_PATH: &str = "/api/auth/login";

/// v1 `_CANCELLED` (`:38`) — the ask was dismissed, or the run stopped, before a code.
pub const CANCELLED: &str = "UniFi sign-in cancelled before a 2FA code was entered.";
/// v1 `_TOO_MANY` (`:39`).
pub const TOO_MANY: &str = "UI.com blocked sign-ins for a few minutes after too many attempts.";
/// v1 `_REJECTED` (`:40`).
pub const REJECTED: &str = "UniFi rejected the saved username or password.";
/// v1 `_CODE_REFUSED` (`:41`) — the console answered 499 a second time, so the code was wrong.
pub const CODE_REFUSED: &str = "Failed - 2FA Error";
/// v1 `_UNREACHABLE` (`:42`).
pub const UNREACHABLE: &str = "Failed - network unreachable";
/// v1 `_CERT_UNTRUSTED` (`:43`).
pub const CERT_UNTRUSTED: &str = "Failed - certificate not trusted";

/// v1 `_sign_in_lock` (`:46`): held across the sign-in only, never across a data call,
/// so a call that already has a session runs while another waits for a code. Rust's
/// `Mutex` has no timed acquire, so the same 0.25 s wait is the same poll v1 wrote.
static SIGN_IN_LOCK: Mutex<()> = Mutex::new(());

/// v1 `Session` (`:49-62`), a `NamedTuple` — the console address and username it was
/// made with, plus the cookie header and CSRF token every call carries. The field names
/// are v1's `_asdict()` keys, which is what the vault row is made of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniFiSession {
    pub url: String,
    pub username: String,
    pub cookie: String,
    pub csrf: String,
}

impl UniFiSession {
    /// v1 `Session.made_with` (`:59-62`).
    pub fn made_with(&self, url: &str, username: &str) -> bool {
        self.url == url && self.username == username
    }
}

/// The pair of callbacks v1 hands the console as `stored` and `keep`
/// (`unifi_rest_handler.py:81-82`, built at `capability.py:44-46`). One trait, because
/// they are one decision: where a signed-in console session is kept between calls.
pub trait SessionStore: Send + Sync {
    /// v1 `_stored_session` (`capability.py:53-54`).
    fn stored(&self) -> Option<UniFiSession>;
    /// v1 `_keep_session` (`capability.py:56-59`).
    fn keep(&self, session: &UniFiSession);
}

/// The run's stop test, v1 `should_stop` (`capability.py:41`), which ends the wait for a
/// code and the wait on the sign-in lock.
pub type StopFlag = Arc<dyn Fn() -> bool + Send + Sync>;

/// v1 `Console` (`:65-90`): everything a call needs to reach the console and sign in.
/// Built per tool call, the way v1 builds it at `capability.py:44`.
pub struct Console {
    pub url: String,
    pub site: String,
    pub username: String,
    pub password: String,
    pub verify_ssl: bool,
    pub sessions: Arc<dyn SessionStore>,
    /// v1 `origin`, the turn a code ask belongs to. Unplugged: the dispatch path hands
    /// an empty kwargs map (`agent/capability.rs:180`), so no turn reaches a tool yet —
    /// row in `rust/plan/agent-style-forks.md`.
    pub origin: Option<Map<String, Value>>,
    /// v1 `should_stop`; same row, same reason.
    pub stop: Option<StopFlag>,
}

impl Console {
    /// v1 `console.url.rstrip('/')` at the one call site that builds a URL (`:181`).
    fn base(&self) -> String {
        self.url.trim_end_matches('/').to_string()
    }

    fn stop_flag(&self) -> Option<&dyn Fn() -> bool> {
        self.stop
            .as_ref()
            .map(|held| held.as_ref() as &dyn Fn() -> bool)
    }

    /// v1 `console.should_stop is not None and console.should_stop()` (`:101,115`).
    fn is_stopped(&self) -> bool {
        self.stop_flag().is_some_and(|stop| stop())
    }

    /// v1 `Console.kept_session` (`:86-90`): a session is never sent to another console
    /// or used for another account.
    fn kept_session(&self) -> Option<UniFiSession> {
        self.sessions
            .stored()
            .filter(|session| session.made_with(&self.url, &self.username))
    }
}

/// v1 `UnifiCallFailed` (`exceptions.py`): one text, raised out of the REST layer and
/// read by the dispatch layer as the tool's `error`.
#[derive(Clone, Debug)]
pub struct UniFiFailure {
    pub text: String,
}

impl UniFiFailure {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }
}

impl std::fmt::Display for UniFiFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text)
    }
}

impl std::error::Error for UniFiFailure {}

/// v1 `raise_for_status()` on a console reply (`:229`), worded as the home capability's
/// REST layer words it so both packages fail alike.
fn http_error(status: u16, path: &str) -> UniFiFailure {
    UniFiFailure::new(format!("HTTP {status} from {path}"))
}

/// v1 `{"error": …}` bodies — the dispatch layer reads only the `error` key
/// (`agent/capability.rs:170-179`), which is what a v1 `UnifiCallFailed` reached.
fn error_body(failure: &UniFiFailure) -> Value {
    let mut body = Map::new();
    body.insert("error".to_string(), Value::String(failure.text.clone()));
    Value::Object(body)
}

/// v1 `_mfa_cookie` (`:94-102`): the half-made sign-in a 499 hands back, read out of
/// `data.mfaCookie`, cut at the first `;`, and only kept if it still looks like a cookie.
fn mfa_cookie(reply: &HttpReply) -> Option<String> {
    let raw = reply
        .body
        .get("data")
        .and_then(|data| data.get("mfaCookie"))
        .and_then(Value::as_str)?;
    let cookie = raw.split(';').next().unwrap_or_default().trim();
    (!cookie.is_empty() && cookie.contains('=')).then(|| cookie.to_string())
}

/// v1 `"; ".join(f"{c.name}={c.value}" for c in resp.cookies)` (`:149`). v1 walks its
/// cookie jar in insertion order; the seam hands back a map, so the pairs are sorted to
/// keep one session string reproducible across calls.
fn cookie_header(cookies: &HashMap<String, String>) -> String {
    let mut names: Vec<&String> = cookies.keys().collect();
    names.sort();
    names
        .iter()
        .map(|name| format!("{name}={}", cookies[*name]))
        .collect::<Vec<String>>()
        .join("; ")
}

/// v1 reads a field off a device, client or rule row as text; `.get(key, "")`.
fn text_of(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// v1 `row.get("name") or row.get("hostname", "")` — an absent, null or empty first
/// choice falls through to the next (`:241,262`).
fn text_or(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .filter(|value| !value.is_empty())
        .map_or_else(
            || text_of(row, keys[keys.len() - 1]),
            |value| value.to_string(),
        )
}

/// v1 `bool(row.get(key, fallback))` (`:266,305-307`).
fn bool_of(row: &Value, key: &str, fallback: bool) -> bool {
    match row.get(key) {
        None | Some(Value::Null) => fallback,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// v1 `.get(key, 0)` on a counter, and a value the console may answer in any JSON shape.
fn count_of(row: &Value, key: &str) -> Value {
    row.get(key).cloned().unwrap_or_else(|| Value::from(0))
}

/// v1 `resp.json().get("data", [])` read as the rows it is (`:236,256,301`).
fn rows(payload: &Value) -> Vec<Value> {
    payload
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The console client — v1's module: sign-in, request helper, and the twelve calls.
pub struct UniFiRest {
    http: Arc<dyn HttpFetch>,
    code: Arc<dyn PromptedCode>,
}

impl UniFiRest {
    pub fn new(http: Arc<dyn HttpFetch>, code: Arc<dyn PromptedCode>) -> Self {
        Self { http, code }
    }

    /// v1 `_send` (`:177-196`): one HTTP call, with the two transport failures that have
    /// their own sentences. A TLS failure that is not a refused certificate propagates
    /// as itself, which is what v1's bare `raise` (`:191`) does — the console answering
    /// https at a plain-http port is not a certificate story.
    fn send(
        &self,
        method: Method,
        console: &Console,
        path: &str,
        headers: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<HttpReply, UniFiFailure> {
        let mut request =
            HttpRequest::new(method, format!("{}{path}", console.base()), REST_TIMEOUT);
        for (name, value) in headers {
            request = request.with_header(name, value);
        }
        request.json = body.cloned();
        request.verify_ssl = console.verify_ssl;

        self.http.send(&request).map_err(|error| match error.kind {
            TransportKind::Tls if error.cert_refused => UniFiFailure::new(CERT_UNTRUSTED),
            TransportKind::Unreachable | TransportKind::Timeout => UniFiFailure::new(UNREACHABLE),
            _ => UniFiFailure::new(error.to_string()),
        })
    }

    /// v1 `_ask_code` (`:104-125`): ask, wait with no time limit, and close the ask on
    /// the way out. Both the wait and the closing are the seam's; a `None` answer is
    /// v1's `_CANCELLED` (`:123-124`).
    fn ask_code(&self, console: &Console) -> Result<String, UniFiFailure> {
        self.code
            .ask("unifi", console.origin.as_ref(), console.stop_flag())
            .ok_or_else(|| UniFiFailure::new(CANCELLED))
    }

    /// v1 `_post_login` (`:128-133`): a failed sign-in is logged before it is read.
    fn post_login(
        &self,
        console: &Console,
        body: Value,
        headers: &[(&str, String)],
    ) -> Result<HttpReply, UniFiFailure> {
        let reply = self.send(Method::Post, console, LOGIN_PATH, headers, Some(&body))?;
        if !reply.ok() {
            laravel::report(laravel::Error::msg(format!(
                "[unifi] sign-in {LOGIN_PATH} returned {}",
                reply.status
            )));
        }
        Ok(reply)
    }

    /// v1 `_log_in` (`:136-158`): password first, then the 2FA round with the half-made
    /// cookie carried as a header — a cookie jar drops one set for a console addressed
    /// by IP (`:146`) — then the session the console hands back.
    fn log_in(&self, console: &Console) -> Result<UniFiSession, UniFiFailure> {
        let mut body = Map::new();
        body.insert(
            "username".to_string(),
            Value::String(console.username.clone()),
        );
        body.insert(
            "password".to_string(),
            Value::String(console.password.clone()),
        );
        body.insert("rememberMe".to_string(), Value::Bool(true));

        let mut reply = self.post_login(console, Value::Object(body.clone()), &[])?;
        if matches!(reply.status, 401 | 403) {
            return Err(UniFiFailure::new(REJECTED));
        }
        let offered = (reply.status == MFA_REQUIRED)
            .then(|| mfa_cookie(&reply))
            .flatten();
        if let Some(made) = offered {
            let mut token_body = body.clone();
            token_body.insert("token".to_string(), Value::String(self.ask_code(console)?));
            reply = self.post_login(console, Value::Object(token_body), &[("Cookie", made)])?;
            if reply.status == MFA_REQUIRED {
                return Err(UniFiFailure::new(CODE_REFUSED));
            }
        }
        if reply.status == 429 {
            return Err(UniFiFailure::new(TOO_MANY));
        }
        if !reply.ok() {
            return Err(http_error(reply.status, LOGIN_PATH));
        }

        let session = UniFiSession {
            url: console.url.clone(),
            username: console.username.clone(),
            cookie: cookie_header(&reply.cookies),
            csrf: reply.header("x-csrf-token"),
        };
        console.sessions.keep(&session);
        Ok(session)
    }

    /// v1 `_sign_in` (`:161-174`): one sign-in per waiting call — whoever gets the lock
    /// first checks whether a newer stored session already answers, and a session that
    /// is the very one that just failed is not an answer.
    fn sign_in(
        &self,
        console: &Console,
        stale: Option<&UniFiSession>,
    ) -> Result<UniFiSession, UniFiFailure> {
        let held = loop {
            match SIGN_IN_LOCK.try_lock() {
                Ok(guard) => break guard,
                Err(TryLockError::WouldBlock) => {
                    if console.is_stopped() {
                        return Err(UniFiFailure::new(CANCELLED));
                    }
                    thread::sleep(SIGN_IN_POLL);
                }
                Err(TryLockError::Poisoned(poisoned)) => break poisoned.into_inner(),
            }
        };
        let result = match console.kept_session() {
            Some(latest) if Some(&latest) != stale => Ok(latest),
            _ => self.log_in(console),
        };
        drop(held);
        result
    }

    /// v1 `_call` (`:215-218`): every console call carries the CSRF token and the cookie.
    fn call(
        &self,
        method: Method,
        console: &Console,
        path: &str,
        session: &UniFiSession,
        body: Option<&Value>,
    ) -> Result<HttpReply, UniFiFailure> {
        let headers = [
            ("Content-Type".to_string(), "application/json".to_string()),
            ("X-CSRF-Token".to_string(), session.csrf.clone()),
            ("Cookie".to_string(), session.cookie.clone()),
        ];
        let carried: Vec<(&str, String)> = headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.clone()))
            .collect();
        self.send(method, console, path, &carried, body)
    }

    /// v1 `_request` (`:221-231`): sign in when there is no session for this console and
    /// account, trade a 401 for one fresh sign-in and one retry, then fail on any other
    /// status. The payload is what the callers shape.
    pub fn request(
        &self,
        method: Method,
        console: &Console,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, UniFiFailure> {
        let kept = console.kept_session();
        let mut session = match kept {
            Some(session) => session,
            None => self.sign_in(console, None)?,
        };
        let mut reply = self.call(method, console, path, &session, body)?;
        if reply.status == 401 {
            session = self.sign_in(console, Some(&session))?;
            reply = self.call(method, console, path, &session, body)?;
        }
        if !reply.ok() {
            return Err(http_error(reply.status, path));
        }
        Ok(reply.payload())
    }

    /// v1 `_site_path` (`:236-237`) — the proxy path every v1 site endpoint uses.
    fn site_path(site: &str, endpoint: &str) -> String {
        format!("/proxy/network/api/s/{site}/{endpoint}")
    }

    /// v1 `_v2_path` (`:240-241`) — traffic rules are the one v2 endpoint.
    fn v2_path(site: &str, endpoint: &str) -> String {
        format!("/v2/api/site/{site}/{endpoint}")
    }

    /// One GET on the proxy path, with the failure already turned into the body a tool
    /// returns. This is the shape every read below shares.
    fn get(&self, console: &Console, endpoint: &str) -> Result<Value, UniFiFailure> {
        let path = Self::site_path(&console.site, endpoint);
        self.request(Method::Get, console, &path, None)
    }

    /// v1 `list_devices` (`:244-262`).
    pub fn list_devices(&self, console: &Console) -> Value {
        let payload = match self.get(console, "stat/device") {
            Ok(payload) => payload,
            Err(failure) => return error_body(&failure),
        };
        let devices: Vec<Value> = rows(&payload)
            .iter()
            .map(|device| {
                Value::Object(Map::from_iter([
                    ("mac".to_string(), Value::String(text_of(device, "mac"))),
                    (
                        "name".to_string(),
                        Value::String(text_or(device, &["name", "hostname"])),
                    ),
                    ("model".to_string(), Value::String(text_of(device, "model"))),
                    ("type".to_string(), Value::String(text_of(device, "type"))),
                    ("ip".to_string(), Value::String(text_of(device, "ip"))),
                    (
                        "state".to_string(),
                        Value::String(
                            if device.get("state").and_then(Value::as_i64) == Some(1) {
                                "online"
                            } else {
                                "offline"
                            }
                            .to_string(),
                        ),
                    ),
                    ("uptime".to_string(), count_of(device, "uptime")),
                    (
                        "version".to_string(),
                        Value::String(text_of(device, "version")),
                    ),
                ]))
            })
            .collect();
        let count = devices.len();
        Value::Object(Map::from_iter([
            ("devices".to_string(), Value::Array(devices)),
            ("count".to_string(), Value::from(count)),
        ]))
    }

    /// v1 `list_clients` (`:265-283`): active clients come from `stat/sta`, every known
    /// client from `rest/user`.
    pub fn list_clients(&self, console: &Console, active_only: bool) -> Value {
        let endpoint = if active_only { "stat/sta" } else { "rest/user" };
        let payload = match self.get(console, endpoint) {
            Ok(payload) => payload,
            Err(failure) => return error_body(&failure),
        };
        let clients: Vec<Value> = rows(&payload)
            .iter()
            .map(|client| {
                Value::Object(Map::from_iter([
                    ("mac".to_string(), Value::String(text_of(client, "mac"))),
                    (
                        "name".to_string(),
                        Value::String(text_or(client, &["name", "hostname"])),
                    ),
                    (
                        "hostname".to_string(),
                        Value::String(text_of(client, "hostname")),
                    ),
                    ("ip".to_string(), Value::String(text_of(client, "ip"))),
                    (
                        "network".to_string(),
                        Value::String(text_of(client, "network")),
                    ),
                    (
                        "is_wired".to_string(),
                        Value::Bool(bool_of(client, "is_wired", false)),
                    ),
                    ("uptime".to_string(), count_of(client, "uptime")),
                ]))
            })
            .collect();
        let count = clients.len();
        Value::Object(Map::from_iter([
            ("clients".to_string(), Value::Array(clients)),
            ("count".to_string(), Value::from(count)),
        ]))
    }

    /// v1 `get_info` (`:286-298`): `health` is the site summary, anything else is read
    /// as a MAC against the device list — matched case-insensitively, and the whole
    /// device row is the answer.
    pub fn get_info(&self, console: &Console, target: &str) -> Value {
        if target == "health" {
            return match self.get(console, "stat/health") {
                Ok(payload) => Value::Object(Map::from_iter([(
                    "health".to_string(),
                    payload
                        .get("data")
                        .cloned()
                        .unwrap_or(Value::Array(Vec::new())),
                )])),
                Err(failure) => error_body(&failure),
            };
        }

        let payload = match self.get(console, "stat/device") {
            Ok(payload) => payload,
            Err(failure) => return error_body(&failure),
        };
        let wanted = target.to_lowercase();
        match rows(&payload)
            .into_iter()
            .find(|device| text_of(device, "mac").to_lowercase() == wanted)
        {
            Some(device) => device,
            None => {
                let mut body = Map::new();
                body.insert(
                    "error".to_string(),
                    Value::String(format!("Device with MAC '{target}' not found")),
                );
                Value::Object(body)
            }
        }
    }

    /// v1 `control_client` (`:301-304`).
    pub fn control_client(
        &self,
        console: &Console,
        mac: &str,
        command: &str,
        extra: &Map<String, Value>,
    ) -> Value {
        self.command(console, "cmd/stamgr", mac, command, extra)
    }

    /// v1 `control_device` (`:307-310`).
    pub fn control_device(
        &self,
        console: &Console,
        mac: &str,
        command: &str,
        extra: &Map<String, Value>,
    ) -> Value {
        self.command(console, "cmd/devmgr", mac, command, extra)
    }

    /// v1's two `cmd/…` bodies, identical apart from the endpoint: `{cmd, mac, **kwargs}`
    /// in, `{status, command, mac}` out.
    fn command(
        &self,
        console: &Console,
        endpoint: &str,
        mac: &str,
        command: &str,
        extra: &Map<String, Value>,
    ) -> Value {
        let mut body = extra.clone();
        body.insert("cmd".to_string(), Value::String(command.to_string()));
        body.insert("mac".to_string(), Value::String(mac.to_string()));
        let path = Self::site_path(&console.site, endpoint);
        match self.request(Method::Post, console, &path, Some(&Value::Object(body))) {
            Ok(_) => Value::Object(Map::from_iter([
                ("status".to_string(), Value::String("ok".to_string())),
                ("command".to_string(), Value::String(command.to_string())),
                ("mac".to_string(), Value::String(mac.to_string())),
            ])),
            Err(failure) => error_body(&failure),
        }
    }

    /// v1 `list_wlans` (`:313-326`).
    pub fn list_wlans(&self, console: &Console) -> Value {
        let payload = match self.get(console, "rest/wlanconf") {
            Ok(payload) => payload,
            Err(failure) => return error_body(&failure),
        };
        let wlans: Vec<Value> = rows(&payload)
            .iter()
            .map(|wlan| {
                Value::Object(Map::from_iter([
                    ("_id".to_string(), Value::String(text_of(wlan, "_id"))),
                    ("name".to_string(), Value::String(text_of(wlan, "name"))),
                    (
                        "enabled".to_string(),
                        Value::Bool(bool_of(wlan, "enabled", true)),
                    ),
                    (
                        "security".to_string(),
                        Value::String(text_of(wlan, "security")),
                    ),
                    (
                        "wpa_mode".to_string(),
                        Value::String(text_of(wlan, "wpa_mode")),
                    ),
                    (
                        "hide_ssid".to_string(),
                        Value::Bool(bool_of(wlan, "hide_ssid", false)),
                    ),
                ]))
            })
            .collect();
        let count = wlans.len();
        Value::Object(Map::from_iter([
            ("wlans".to_string(), Value::Array(wlans)),
            ("count".to_string(), Value::from(count)),
        ]))
    }

    /// v1 `update_wlan` (`:329-331`).
    pub fn update_wlan(
        &self,
        console: &Console,
        wlan_id: &str,
        updates: &Map<String, Value>,
    ) -> Value {
        let path = Self::site_path(&console.site, &format!("rest/wlanconf/{wlan_id}"));
        self.updated(Method::Put, console, &path, "wlan_id", wlan_id, updates)
    }

    /// v1 `list_port_forwards` (`:334-348`).
    pub fn list_port_forwards(&self, console: &Console) -> Value {
        let payload = match self.get(console, "rest/portforward") {
            Ok(payload) => payload,
            Err(failure) => return error_body(&failure),
        };
        let rules: Vec<Value> = rows(&payload)
            .iter()
            .map(|rule| {
                Value::Object(Map::from_iter([
                    ("_id".to_string(), Value::String(text_of(rule, "_id"))),
                    ("name".to_string(), Value::String(text_of(rule, "name"))),
                    (
                        "enabled".to_string(),
                        Value::Bool(bool_of(rule, "enabled", true)),
                    ),
                    ("proto".to_string(), Value::String(text_of(rule, "proto"))),
                    (
                        "dst_port".to_string(),
                        Value::String(text_of(rule, "dst_port")),
                    ),
                    ("fwd".to_string(), Value::String(text_of(rule, "fwd"))),
                    (
                        "fwd_port".to_string(),
                        Value::String(text_of(rule, "fwd_port")),
                    ),
                ]))
            })
            .collect();
        let count = rules.len();
        Value::Object(Map::from_iter([
            ("rules".to_string(), Value::Array(rules)),
            ("count".to_string(), Value::from(count)),
        ]))
    }

    /// v1 `update_port_forward` (`:351-353`).
    pub fn update_port_forward(
        &self,
        console: &Console,
        rule_id: &str,
        updates: &Map<String, Value>,
    ) -> Value {
        let path = Self::site_path(&console.site, &format!("rest/portforward/{rule_id}"));
        self.updated(Method::Put, console, &path, "rule_id", rule_id, updates)
    }

    /// v1 `create_port_forward` (`:356-359`): the created row comes back, or an empty
    /// object when the console answered no data.
    pub fn create_port_forward(&self, console: &Console, rule: &Map<String, Value>) -> Value {
        let path = Self::site_path(&console.site, "rest/portforward");
        match self.request(
            Method::Post,
            console,
            &path,
            Some(&Value::Object(rule.clone())),
        ) {
            Ok(payload) => {
                let created = rows(&payload);
                Value::Object(Map::from_iter([
                    ("status".to_string(), Value::String("ok".to_string())),
                    (
                        "rule".to_string(),
                        created
                            .first()
                            .cloned()
                            .unwrap_or(Value::Object(Map::new())),
                    ),
                ]))
            }
            Err(failure) => error_body(&failure),
        }
    }

    /// v1 `list_traffic_rules` (`:362-375`): the v2 endpoint answers either a bare list
    /// or a `data` array.
    pub fn list_traffic_rules(&self, console: &Console) -> Value {
        let path = Self::v2_path(&console.site, "trafficrules");
        let payload = match self.request(Method::Get, console, &path, None) {
            Ok(payload) => payload,
            Err(failure) => return error_body(&failure),
        };
        let gathered = match &payload {
            Value::Array(rules) => rules.clone(),
            _ => rows(&payload),
        };
        let rules: Vec<Value> = gathered
            .iter()
            .map(|rule| {
                Value::Object(Map::from_iter([
                    ("_id".to_string(), Value::String(text_of(rule, "_id"))),
                    (
                        "description".to_string(),
                        Value::String(text_of(rule, "description")),
                    ),
                    (
                        "enabled".to_string(),
                        Value::Bool(bool_of(rule, "enabled", true)),
                    ),
                    ("action".to_string(), Value::String(text_of(rule, "action"))),
                    (
                        "matching_target".to_string(),
                        Value::String(text_of(rule, "matching_target")),
                    ),
                ]))
            })
            .collect();
        let count = rules.len();
        Value::Object(Map::from_iter([
            ("rules".to_string(), Value::Array(rules)),
            ("count".to_string(), Value::from(count)),
        ]))
    }

    /// v1 `update_traffic_rule` (`:378-380`).
    pub fn update_traffic_rule(
        &self,
        console: &Console,
        rule_id: &str,
        updates: &Map<String, Value>,
    ) -> Value {
        let path = Self::v2_path(&console.site, &format!("trafficrules/{rule_id}"));
        self.updated(Method::Put, console, &path, "rule_id", rule_id, updates)
    }

    /// The three v1 `update_*` bodies, identical apart from the endpoint and the key the
    /// id is echoed under: `{status, <id key>, updated: list(updates.keys())}`.
    fn updated(
        &self,
        method: Method,
        console: &Console,
        path: &str,
        id_key: &str,
        id: &str,
        updates: &Map<String, Value>,
    ) -> Value {
        match self.request(method, console, path, Some(&Value::Object(updates.clone()))) {
            Ok(_) => {
                let keys: Vec<Value> = updates
                    .keys()
                    .map(|key| Value::String(key.clone()))
                    .collect();
                Value::Object(Map::from_iter([
                    ("status".to_string(), Value::String("ok".to_string())),
                    (id_key.to_string(), Value::String(id.to_string())),
                    ("updated".to_string(), Value::Array(keys)),
                ]))
            }
            Err(failure) => error_body(&failure),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::ports::{NoCode, TransportError};
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};

    /// The console in miniature: replies come off a queue, and every URL asked for is
    /// kept, so a test can see how many calls a sign-in and a retry took.
    #[derive(Default)]
    struct FakeHttp {
        replies: Mutex<VecDeque<Result<HttpReply, TransportError>>>,
        seen: Mutex<Vec<String>>,
    }

    impl FakeHttp {
        fn with(replies: Vec<Result<HttpReply, TransportError>>) -> Self {
            Self {
                replies: Mutex::new(replies.into()),
                seen: Mutex::new(Vec::new()),
            }
        }

        fn urls(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    impl HttpFetch for FakeHttp {
        fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError> {
            self.seen.lock().unwrap().push(request.url.clone());
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Ok(HttpReply::ok_json(200, Value::Object(Map::new()))))
        }
    }

    #[derive(Default)]
    struct Held {
        session: Mutex<Option<UniFiSession>>,
    }

    impl SessionStore for Held {
        fn stored(&self) -> Option<UniFiSession> {
            self.session.lock().unwrap().clone()
        }
        fn keep(&self, session: &UniFiSession) {
            *self.session.lock().unwrap() = Some(session.clone());
        }
    }

    fn console_on(http: Arc<FakeHttp>, held: Arc<Held>) -> (UniFiRest, Console) {
        let handle = Console {
            // No trailing slash: v1 strips it when it reads the credential
            // (`capability.py:77`), so `Session.made_with` (`:59-61`) always compares
            // two unslashed addresses and a stored session survives.
            url: "https://10.10.0.1:8443".to_string(),
            site: "default".to_string(),
            username: "dylan".to_string(),
            password: "hunter2".to_string(),
            verify_ssl: false,
            sessions: held,
            origin: None,
            stop: None,
        };
        (UniFiRest::new(http, Arc::new(NoCode)), handle)
    }

    fn signed_in() -> HttpReply {
        let mut reply = HttpReply::ok_json(200, Value::Object(Map::new()));
        reply.cookies = HashMap::from([("unifilb".to_string(), "abc123".to_string())]);
        reply.headers = HashMap::from([("X-CSRF-Token".to_string(), "token-1".to_string())]);
        reply
    }

    #[test]
    fn a_499_hands_back_only_the_half_made_cookie() {
        let reply = HttpReply::ok_json(
            499,
            serde_json::json!({"data": {"mfaCookie": "unifilb=abc; Path=/; HttpOnly"}}),
        );
        assert_eq!(mfa_cookie(&reply).as_deref(), Some("unifilb=abc"));

        let bare = HttpReply::ok_json(
            499,
            serde_json::json!({"data": {"mfaCookie": "nothing here"}}),
        );
        assert!(mfa_cookie(&bare).is_none());

        let not_json = HttpReply::ok_json(499, Value::Null);
        assert!(mfa_cookie(&not_json).is_none());
    }

    #[test]
    fn a_stale_session_is_traded_for_one_sign_in_and_one_retry() {
        let held = Arc::new(Held::default());
        *held.session.lock().unwrap() = Some(UniFiSession {
            url: "https://10.10.0.1:8443".to_string(),
            username: "dylan".to_string(),
            cookie: "unifilb=old".to_string(),
            csrf: "token-0".to_string(),
        });
        let http = Arc::new(FakeHttp::with(vec![
            Ok(HttpReply::ok_json(401, Value::Object(Map::new()))),
            Ok(signed_in()),
            Ok(HttpReply::ok_json(
                200,
                serde_json::json!({"data": [{"mac": "AA:BB", "state": 1}]}),
            )),
        ]));
        let (rest, handle) = console_on(Arc::clone(&http), held);
        let body = rest.list_devices(&handle);
        assert_eq!(body["count"], 1);
        assert_eq!(body["devices"][0]["state"], "online");
        assert_eq!(
            http.urls(),
            [
                "https://10.10.0.1:8443/proxy/network/api/s/default/stat/device",
                "https://10.10.0.1:8443/api/auth/login",
                "https://10.10.0.1:8443/proxy/network/api/s/default/stat/device",
            ]
        );
    }

    #[test]
    fn nobody_to_ask_cancels_the_sign_in() {
        let held = Arc::new(Held::default());
        let http = Arc::new(FakeHttp::with(vec![Ok(HttpReply::ok_json(
            499,
            serde_json::json!({"data": {"mfaCookie": "unifilb=abc; Path=/"}}),
        ))]));
        let (rest, handle) = console_on(http, held);
        assert_eq!(rest.list_devices(&handle)["error"], CANCELLED);
    }

    #[test]
    fn a_refused_certificate_and_a_plain_tls_failure_say_different_things() {
        let held = Arc::new(Held::default());
        let (refused, handle) = console_on(
            Arc::new(FakeHttp::with(vec![Err(TransportError::new(
                TransportKind::Tls,
                "handshake",
            )
            .cert_refused())])),
            Arc::clone(&held),
        );
        assert_eq!(refused.list_devices(&handle)["error"], CERT_UNTRUSTED);

        let (plain, _) = console_on(
            Arc::new(FakeHttp::with(vec![Err(TransportError::new(
                TransportKind::Tls,
                "wrong port",
            ))])),
            held,
        );
        assert_eq!(
            plain.list_devices(&handle)["error"],
            "certificate: wrong port"
        );
    }
}
