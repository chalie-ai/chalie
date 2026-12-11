//! The seams every capability's external I/O sits behind.
//!
//! v1 talks to the world inline — `requests`, `websocket`, `imaplib`, `smtplib`,
//! `subprocess` — which is why its capability tests monkey-patch modules. Here the
//! protocol work stays in the capability (framing, retries, payload shaping,
//! message text) and only the socket handover is a trait object, cited to the v1
//! call site it replaces.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Map, Value};

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

/// v1 calls `requests.get` / `requests.post` per handler:
/// `home_capability/ha_rest_handler.py:30` (`_get`), `:41` (`_post`),
/// `telegram_capability/bot_api.py:29` (`post`),
/// `ubiquiti_capability/unifi_rest_handler.py:178` (`_send`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Patch,
    /// UniFi updates a WLAN, a port forward and a traffic rule with `PUT`
    /// (`ubiquiti_capability/unifi_rest_handler.py:313,338,370`).
    Put,
    Delete,
    /// CardDAV and CalDAV ask a collection for its properties with `PROPFIND`
    /// (`capabilities/mail/dav.rs`), which is not a verb a REST client would ever send.
    Propfind,
    /// A `REPORT` is how a CalDAV server is asked for the events in a time range
    /// (`davclient.py:714`).
    Report,
}

/// One request as the v1 call sites build it: per-call timeout, per-call
/// `verify_ssl`, optional JSON or form body, and the cookies UniFi carries
/// between the sign-in POST and the console calls
/// (`unifi_rest_handler.py:93` `_mfa_cookie`, `:50` `Session`).
#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Map<String, Value>,
    pub json: Option<Value>,
    pub form: Option<Map<String, Value>>,
    /// A body written out byte for byte, with the content type that has to travel with it.
    /// Neither JSON nor a form: a `PROPFIND` body is XML and a DAV server refuses the
    /// request outright when it isn't served as `application/xml`.
    pub raw: Option<RawBody>,
    pub cookies: HashMap<String, String>,
    pub timeout: Duration,
    pub verify_ssl: bool,
}

impl HttpRequest {
    pub fn new(method: Method, url: String, timeout: Duration) -> Self {
        Self {
            method,
            url,
            headers: Map::new(),
            json: None,
            form: None,
            raw: None,
            cookies: HashMap::new(),
            timeout,
            verify_ssl: true,
        }
    }

    pub fn with_raw(mut self, content_type: &str, text: impl Into<String>) -> Self {
        self.raw = Some(RawBody {
            content_type: content_type.to_string(),
            text: text.into(),
        });
        self
    }

    pub fn with_header(mut self, key: &str, value: &str) -> Self {
        self.headers
            .insert(key.to_string(), Value::String(value.to_string()));
        self
    }
}

/// A verbatim body: the XML a DAV request carries and the content type it must be
/// served with.
#[derive(Clone, Debug)]
pub struct RawBody {
    pub content_type: String,
    pub text: String,
}

/// v1 `resp.status_code`, `resp.json()` / `resp.text`, and the cookies v1 reads
/// off `resp.cookies`.
#[derive(Clone, Debug)]
pub struct HttpReply {
    pub status: u16,
    pub body: Value,
    pub text: String,
    pub cookies: HashMap<String, String>,
    /// v1 `resp.headers`, read case-insensitively because requests is: UniFi takes
    /// its CSRF token from `x-csrf-token`
    /// (`ubiquiti_capability/unifi_rest_handler.py:157-160`).
    pub headers: HashMap<String, String>,
}

impl HttpReply {
    pub fn ok_json(status: u16, body: Value) -> Self {
        Self {
            status,
            body,
            text: String::new(),
            cookies: HashMap::new(),
            headers: HashMap::new(),
        }
    }

    /// v1 `resp.headers.get(name, "")`, which matches any casing.
    pub fn header(&self, name: &str) -> String {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }

    /// v1 `resp.json()` inside a `try`, falling back to the text body.
    pub fn payload(&self) -> Value {
        if self.body.is_null() {
            Value::String(self.text.clone())
        } else {
            self.body.clone()
        }
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// v1 lets `requests.exceptions.SSLError` / `ConnectionError` reach the handler,
/// where `unifi_rest_handler.py:196` (`_certificate_refused`) and `:42-43`
/// (`_UNREACHABLE`, `_CERT_UNTRUSTED`) turn them into the user-facing lines. The
/// kind stands in for the exception type so the capability keeps that mapping as
/// data rather than as string sniffing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportKind {
    Tls,
    Unreachable,
    Timeout,
    Other,
}

#[derive(Clone, Debug)]
pub struct TransportError {
    pub kind: TransportKind,
    pub message: String,
    /// v1 `unifi_rest_handler._certificate_refused` (`:194-203`) walks the exception
    /// chain for an `SSLCertVerificationError`: a console whose certificate fails the
    /// check gets its own sentence, while another TLS failure (https at a plain-http
    /// port) is left to propagate as itself.
    pub cert_refused: bool,
}

impl TransportError {
    pub fn new(kind: TransportKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            cert_refused: false,
        }
    }

    pub fn cert_refused(mut self) -> Self {
        self.cert_refused = true;
        self
    }
}

/// v1 splices the raised exception straight into its user-facing lines
/// (`home_capability/capability.py:66`, `:93`), so the transport failure has to print
/// as one sentence. The kind is what v1's exception class was.
impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.kind {
            TransportKind::Tls => "certificate",
            TransportKind::Unreachable => "unreachable",
            TransportKind::Timeout => "timeout",
            TransportKind::Other => "http",
        };
        write!(f, "{kind}: {}", self.message)
    }
}

impl std::error::Error for TransportError {}

/// The single HTTP handover. Left unplugged: pass 11 (outbound clients) — row in
/// `rust/plan/agent-style-forks.md`.
pub trait HttpFetch: Send + Sync {
    fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError>;
}

// ---------------------------------------------------------------------------
// Home Assistant
// ---------------------------------------------------------------------------

/// The WebSocket half of Home Assistant: `home_capability/ha_ws_handler.py:54`
/// (`start`), `:67` (`stop`), `:74` (`subscribe`), `:78` (`unsubscribe`), `:51`
/// (`is_alive`). The reconnect ladder — `_RECONNECT_BASE` 5s doubling to
/// `_RECONNECT_MAX` 60s (`ha_ws_handler.py:22-23`, driven at `:104-148`) — belongs
/// to the implementation of this seam, not to the capability: the capability
/// decides *which* entities to watch and what an event means.
pub trait HomeEvents: Send + Sync {
    fn start(&self, ws_url: &str, token: &str);

    fn stop(&self);

    fn is_alive(&self) -> bool;

    fn subscribe(&self, entity_id: &str) -> bool;

    fn unsubscribe(&self, entity_id: &str);

    /// v1 pushes each state change into the capability through the `on_event`
    /// callback (`ha_ws_handler.py:39`, consumed at `capability.py:31-44`) which
    /// then ingests the queue (`capability.py:106`). Draining instead of calling
    /// in keeps the WS thread out of the capability's lock graph.
    fn drain(&self) -> Vec<Value>;
}

// ---------------------------------------------------------------------------
// Telegram
// ---------------------------------------------------------------------------

/// v1 posts to `{base}/bot{token}/{method}` with a JSON body and a 15s timeout
/// (`bot_api.py:16-17,36-48`) and answers with `Outcome(result, status, error)`
/// (`bot_api.py:19-25`): the envelope's `result` field, the HTTP status — 0 when
/// Telegram could not be reached — and a token-free reason that is empty on
/// success. Every Bot API call v1 makes — `getUpdates` (`reply_wait.py:120,144,182`),
/// `deleteWebhook` (`reply_wait.py:32`), `sendMessage` (`capability.py:251`) — is
/// that one call with a different method name, so the seam has one method and the
/// capability keeps the offset, retry and pause-after logic. The two extra
/// arguments are v1's: the per-call timeout (`bot_api.py:30,42,47`), which
/// long-polling lengthens by the `poll_timeout`, and the `(field, path)` upload a
/// media send adds (`bot_api.py:31,44-48`), the file going up under that field name.
pub trait TelegramApi: Send + Sync {
    fn call(
        &self,
        token: &str,
        method: &str,
        payload: &Map<String, Value>,
        timeout: Option<Duration>,
        upload: Option<(&str, &str)>,
    ) -> TelegramOutcome;
}

/// v1 `bot_api.Outcome` (`bot_api.py:19-25`). v1 spells "no error" as the empty
/// string (`bot_api.py:66`, tested at `reply_wait.py:123,147,184`); `Option` is the
/// same fact in Rust. A `status` of 0 is v1's could-not-reach case (`bot_api.py:49-50`).
#[derive(Clone, Debug)]
pub struct TelegramOutcome {
    pub result: Option<Value>,
    pub status: u16,
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Mail
// ---------------------------------------------------------------------------

/// One of the seven filters v1's `search_email` accepts (`capability.py:786-795`),
/// carried to the seam as a shape rather than smuggled through a string.
///
/// Documented against v1's `search()` (`imap_handler.py:328-355`), which appends to
/// the criterion list in this order: `Sender` at `:335-337`
/// (`criteria.extend(["FROM", sender])`), `Subject` at `:338-340`
/// (`["SUBJECT", subject]`), `Keyword` at `:341-343` (`["TEXT", keyword]`), `DateFrom`
/// at `:344-346` (`["SINCE", _imap_date(date_from)]`), `DateTo` at `:347-349`
/// (`["BEFORE", _imap_date(date_to)]`) and `Unanswered` at `:350-352`
/// (`criteria.append("UNANSWERED")`), the only one with no value. Each is echoed back
/// to the caller under the same name, and the dates are echoed **verbatim**: v1 writes
/// the param into `query` at `:346` and `:349` and renders `_imap_date` (`:83-88`)
/// only for the server (the search probes are recorded in `mail::imap_session`, S1).
///
/// `Triage` is v1's seventh param (`:353-355`), lower-cased and never stripped. The
/// server is never told about it: the handler filters the rows it got back
/// (`:370-371`) and then counts what is left (`:383`), so `count` comes back under the
/// cap. It is still echoed (`:355`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchCriterion {
    /// v1's `sender`, stripped at `:330` and sent as `FROM`: `imap_handler.py:335-337`.
    Sender(String),
    /// v1's `subject`, stripped at `:331` and sent as `SUBJECT`: `:338-340`.
    Subject(String),
    /// v1's `keyword`, stripped at `:332` and sent as `TEXT`: `:341-343`. The param the
    /// model is handed is spelled the same way (`capability.py:788`).
    Keyword(String),
    /// v1's `date_from`, stripped at `:333`, rendered by `_imap_date` (`:83-88`) for
    /// the server and echoed as this value: `:344-346`.
    DateFrom(String),
    /// v1's `date_to`, the same shape as [`SearchCriterion::DateFrom`] but a `BEFORE`
    /// bound: `:347-349`.
    DateTo(String),
    /// v1's `unanswered`, tested for truthiness rather than stripped (`:350`), so it
    /// is only ever present when a caller asked for it: `:350-352`.
    Unanswered,
    /// v1's `triage`, folded at `:353`, echoed at `:355` and applied to the rows at
    /// `:370-371`. v1 folds it once; a caller that hands it unfolded is folded again
    /// by the handler, which is the same value by `:353`.
    Triage(String),
}

impl SearchCriterion {
    /// v1's param name, which is also the key it is echoed under in the `query`
    /// object (`imap_handler.py:337`, `:340`, `:343`, `:346`, `:349`, `:352`, `:355`,
    /// returned at `:383`).
    #[must_use]
    pub fn key(&self) -> &'static str {
        match self {
            Self::Sender(_) => "sender",
            Self::Subject(_) => "subject",
            Self::Keyword(_) => "keyword",
            Self::DateFrom(_) => "date_from",
            Self::DateTo(_) => "date_to",
            Self::Unanswered => "unanswered",
            Self::Triage(_) => "triage",
        }
    }

    /// Whether this filter reaches the wire. `triage` never does — v1 filters the rows
    /// after the search (`imap_handler.py:370-371`) — and every other param is read as
    /// absent once stripped, which is the shape of v1's
    /// `sender = (params.get("sender") or "").strip()` at `:330` followed by
    /// `if sender:` at `:335`. A value that arrives here is meant to be stripped
    /// already; the trim is the belt, so no caller can talk the wire into a `FROM`
    /// with nothing after it.
    #[must_use]
    pub fn is_criterion(&self) -> bool {
        match self {
            Self::Triage(_) => false,
            Self::Unanswered => true,
            Self::Sender(value)
            | Self::Subject(value)
            | Self::Keyword(value)
            | Self::DateFrom(value)
            | Self::DateTo(value) => !value.trim().is_empty(),
        }
    }
}

/// The IMAP half: v1 opens a client per call (`capability.py:469`
/// `_open_imap_client`) and runs one closure against it (`capability.py:498`
/// `_run_imap`). The methods below are that closure's shape, one per v1 handler:
/// `_th_search_email` (`capability.py:517`), `_th_read_email` (`:520`),
/// `_th_download_attachments` (`:523`), `_th_draft_email` (`:526`),
/// `_th_manage_email` (`:531`), `_th_send_email` (`:538`), `_th_reply_email`
/// (`:547`), `_th_forward_email` (`:588`). The protocol work — `imaplib` search,
/// FETCH bodies, MIME parsing, COPY/MOVE/STORE — is this seam's job; the
/// capability keeps the watermark, the account resolution and the result shaping.
pub trait ImapSession: Send + Sync {
    fn search(&self, criteria: &[SearchCriterion], limit: usize) -> Value;

    /// Reads one message by UID. `full` is accepted and deliberately unused:
    /// v1 `read_email` (`imap_handler.py:392-422`) always fetches the whole
    /// message (`:402`) over a read-only `INBOX` (`:401`) and has no header-only
    /// variant of the read path, so no value of `full` changes what goes on the
    /// wire. Returns v1's keys — `uid`, `message_id`, `subject`, `from_name`,
    /// `from_addr`, `date`, `body`, and `attachments` only when the list is
    /// non-empty (`:416-418`) — or `{"error": "Email UID <uid> not found"}`
    /// (`:404`) when the server does not answer for it.
    fn read(&self, uid: &str, full: bool) -> Value;

    fn attachments(&self, uid: &str, dir: Option<&str>) -> Value;

    fn draft(&self, to: &str, subject: &str, body: &str) -> Value;

    fn manage(&self, action: &str, uid: &str, folder: Option<&str>) -> Value;
}

/// Opening and closing the session: v1 `_open_imap_client` and the IMAP part of
/// `disconnect` (`capability.py:469-482,329-342`).
pub trait ImapMail: Send + Sync {
    fn open(&self) -> Option<Box<dyn ImapSession>>;
}

/// The SMTP half: v1 builds `SmtpCreds` from the stored keys (`capability.py:453`
/// `_load_smtp_creds`) and sends through the `SmtpCreds` helper in
/// `mail_capability/imap_handler.py`.
pub trait MailTransport: Send + Sync {
    fn send(&self, to: &[String], subject: &str, body: &str, cc: &[String]) -> Value;

    fn reply(&self, to: &str, subject: &str, body: &str) -> Value;

    fn forward(&self, to: &[String], subject: &str, body: &str) -> Value;
}

/// A new calendar event, as v1's `create_event` receives it (`caldav_handler.py:304-383`,
/// over the params assembled at `capability.py:656-657`).
///
/// A struct rather than six positional `&str`s because v1 reads every value out of one
/// params dict, and `summary`-then-`start`-then-`end`-then-`note` in a signature is an
/// invitation to transpose two of them silently. `Option` is load-bearing, not tidying:
/// `location`, `description` and `RRULE` are written **only when truthy** (`:349-359`),
/// so `None` and `Some("")` both mean "omit" here, and only `recurrence` distinguishes
/// further — a *present but invalid* rule is its own error (`:356-358`), never a drop.
/// `calendar` is a **preference**: v1 picks the case-sensitive name match and otherwise
/// takes `calendars[0]` (`:331-334`), so an unknown calendar is not an error.
///
/// Why `create` takes this while `update` still takes a map: the two v1 paths really do
/// differ. Creation has a fixed field set; `_apply_event_updates` (`:407-437`) keys on
/// *presence*, and the guards are asymmetric — `summary`/`dtstart`/`dtend` test
/// `in params and params[...] is not None` (so `""` **blanks** the property), while
/// `location`/`description`/`recurrence` test `in params` and then truthiness (so `""`
/// **removes** it). A map states that directly; a struct would hide the difference.
#[derive(Clone, Debug, Default)]
pub struct EventDraft {
    /// v1 `summary`, stripped at `:312`; empty is the error at `:316-317`.
    pub summary: String,
    /// v1 `dtstart`, stripped at `:313`, `parse_utc` at `:324`.
    pub start: String,
    /// v1 `dtend`, stripped at `:314`, `parse_utc` at `:325`; empty is `:320-321`.
    pub end: String,
    /// v1 `description` (`:338`), written only when truthy.
    pub note: Option<String>,
    /// v1 `location` (`:337`), written only when truthy.
    pub location: Option<String>,
    /// v1 `calendar_name` (`:339`) — matched at `:331-334`, falling back to the first
    /// calendar the server lists.
    pub calendar: Option<String>,
    /// v1 `recurrence` (`:340`), an RRULE string handed to `vRecur.from_ical`.
    pub recurrence: Option<String>,
}

/// The CalDAV half: v1 opens a client per call (`capability.py:483`
/// `_open_caldav_client`), runs one closure (`capability.py:643` `_run_caldav`);
/// the handlers are `_th_create_event` (`:656`), `_th_update_event` (`:659`),
/// `_th_delete_event` (`:662`), `_th_list_events` (`:665`), `_th_get_event`
/// (`:668`), `_th_find_free_slots` (`:671`), `_th_get_attendees` (`:676`).
pub trait CalendarStore: Send + Sync {
    fn create(&self, event: &EventDraft) -> Value;

    fn update(&self, uid: &str, updates: &Map<String, Value>) -> Value;

    fn delete(&self, uid: &str) -> Value;

    fn list(&self, start: &str, end: &str) -> Value;

    /// v1 `get_event` (`caldav_handler.py:514-546`) branches on *which param the
    /// caller set*, never on the shape of the string: a non-empty `uid` searches by
    /// UID (`:526-530`), otherwise a non-empty `title` does a unique substring match
    /// (`:532-540`); both empty is the error at `:524-525`. Carrying one identifier
    /// here destroys that distinction and makes the tool card's promise of title
    /// matching (`capability.rs:2328`) unsatisfiable, so the seam carries both and
    /// the precedence stays v1's.
    fn get(&self, uid: &str, title: &str) -> Value;

    fn free_slots(&self, start: &str, end: &str) -> Value;

    fn attendees(&self, uid: &str) -> Value;
}

/// The CardDAV half, including the contact index v1 feeds from it
/// (`capability.py:421` `_monitor_carddav`, `contact_resolver.py:50`
/// `index_contact_profile`).
pub trait ContactSource: Send + Sync {
    fn list(&self, query: Option<&str>) -> Value;

    fn get(&self, identifier: &str) -> Value;

    fn profiles(&self) -> Vec<Map<String, Value>>;
}

/// v1 `email_triage.classify_email` (`email_triage.py:58-74`) compares the built
/// email text (`:47` `_build_email_text`) against the cosine similarity of the
/// anchor embeddings (`:16` `_TRIAGE_ANCHORS`, `:34` `_get_anchor_embeddings`).
/// The embedding store is wave 5's vectors work, so triage is a seam here.
pub trait EmailTriage: Send + Sync {
    fn classify(&self, item: &Map<String, Value>) -> Option<String>;
}

// ---------------------------------------------------------------------------
// Human-in-the-loop input
// ---------------------------------------------------------------------------

/// v1 asks the user for a 2FA code over the messaging layer and blocks the
/// sign-in until it lands: `ubiquiti_capability/unifi_rest_handler.py:104`
/// (`_ask_code`) with `:109` (`on_reply`), timing out to `_CANCELLED` (`:38`).
/// v1 asks the user for a 2FA code and waits: `AskUser.code(CodeAsk { service,
/// origin }, on_reply)` (`unifi_rest_handler.py:110-112`), polled every
/// `_POLL_SECONDS` (`:113-116`) and cancelled on the way out (`:117-120`). There is
/// deliberately **no time limit** (`:104-107`): the wait ends on an answer, a
/// dismiss, or the run stopping, so the seam takes no timeout and `stop` is the
/// run's own test.
pub trait PromptedCode: Send + Sync {
    fn ask(
        &self,
        service: &str,
        origin: Option<&Map<String, Value>>,
        stop: Option<&dyn Fn() -> bool>,
    ) -> Option<String>;
}

/// The default: nobody to ask, so a code-required sign-in stops with v1's
/// `_CANCELLED` line instead of hanging.
pub struct NoCode;

impl PromptedCode for NoCode {
    fn ask(
        &self,
        _service: &str,
        _origin: Option<&Map<String, Value>>,
        _stop: Option<&dyn Fn() -> bool>,
    ) -> Option<String> {
        None
    }
}

// ---------------------------------------------------------------------------
// AppleScript (iMessage only)
// ---------------------------------------------------------------------------

/// v1 runs an AppleScript through `subprocess` and reads a tagged line out of
/// stdout: `imessage_capability/capability.py:57` (`_SEND_SCRIPT`), `:91`
/// (`_hand_to_messages`), `:117` (`_outcome`). `-1743` is the
/// automation-permission error (`:47` `_NOT_PERMITTED`) and `CHALIE_IMESSAGE` the
/// result tag (`:49`).
/// What `osascript` answered. v1 runs it with `check=False`, so a non-zero exit is
/// still an *answer* — the script's own `on error` block tags stdout with the
/// reason (`capability.py:74-77`) — and it is read as a `CompletedProcess`
/// (`capability.py:117`).
#[derive(Clone, Debug, Default)]
pub struct ScriptOutcome {
    pub stdout: String,
    pub stderr: String,
    /// v1 `done.returncode`, kept signed because a signalled process is negative.
    pub status: i32,
}

/// The only two ways v1's `subprocess.run` fails outright: the binary is absent
/// (`except FileNotFoundError`, `capability.py:100-102`) and the 60s handover
/// times out (`except subprocess.TimeoutExpired`, `:104-110`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleScriptFailure {
    NotFound,
    TimedOut,
}

/// v1 feeds the script on stdin as fixed text and passes the handle, the message
/// and the attachment path as `on run argv` (`capability.py:92-98`), so nothing the
/// user or the model wrote ever becomes part of the script. The seam keeps that
/// split: `args` are argv, never interpolated.
pub trait AppleScript: Send + Sync {
    fn run(
        &self,
        script: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<ScriptOutcome, AppleScriptFailure>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_body_falls_back_to_the_text() {
        let reply = HttpReply {
            status: 200,
            body: Value::Null,
            text: "not json".to_string(),
            cookies: HashMap::new(),
            headers: HashMap::new(),
        };
        assert_eq!(reply.payload(), Value::String("not json".to_string()));
        assert!(reply.ok());
    }

    #[test]
    fn a_3xx_is_not_ok_and_a_2xx_is() {
        assert!(HttpReply::ok_json(204, Value::Null).ok());
        assert!(!HttpReply::ok_json(302, Value::Null).ok());
        assert!(!HttpReply::ok_json(499, Value::Null).ok());
    }
}
