//! The mail capability — v1 `capability.py` (1,045 lines), ported whole.
//!
//! # Baseline — which v1 every `capability.py:` cite below means
//!
//! Three revisions of v1 sit on this disk and one of them ships:
//!
//! * `/Users/dylangrech/.chalie/app/backend/capabilities/mail_capability/capability.py`
//!   is **1.4.5** — what the user actually runs, and the baseline for every cite here.
//! * `/Users/dylangrech/dev/chalie-v1tip/backend/…` is **1.4.3**.
//! * `<repo>/backend/…` is **1.4.1**, git-tracked, therefore present inside every
//!   worktree: a relative `find . -name capability.py` finds that one first and it is
//!   never the right answer. Nothing in this file is cited through a relative path.
//!
//! Measured with `cmp` on 11 Dec: all six `mail_capability/*.py` files, plus
//! `capabilities/base.py` and `manifest.yaml`, are byte-identical between 1.4.5 and 1.4.3,
//! so every line number below reads the same in both trees — but the shipped path is the
//! one named.
//!
//! A dependency's shape is attributed to the dependency with its version, never to v1.
//! Concretely: there is no `CALENDAR_LIST_PROPS` and no `ICALH` anywhere in v1's
//! `backend/` (measured: zero hits) — the PROPFIND attribute sets belong to caldav 3.7.0,
//! and v1 asks for a calendar list only by calling `principal.calendars()`
//! (`caldav_handler.py:181`, `:330`, `:386`, `:475`, `:611`).
//!
//! What lives here: the type and its nine seams, the credential keys, the guard
//! shapes, the seventeen tool handlers, the four schema builders, and the lifecycle
//! block — `configure` (`capability.py:218-244`), `connect` (`:250-323`),
//! `disconnect` (`:329-337`), `ingest` (`:343-403`), `understand` (`:409-415`) and the
//! monitor half of the pipeline (`:421-447`). Each method is cited to the v1 line it
//! ports; the helpers v1 kept private are named in the section they serve.
//!
//! # The oracle
//!
//! Every Python behaviour below was probed against the shipped v1 interpreter, not a
//! scratch venv and not v1's dependency floors:
//! `/Users/dylangrech/.chalie/venv/bin/python` — python 3.11.14, caldav 3.7.0,
//! imapclient 4.1.0, icalendar 7.3.0, vobject 0.9.9, requests 2.34.2, PyYAML 6.0.3.
//! Script and transcript, outside the repo:
//! `/private/tmp/mailcfg-probes/lifecycle_probes.py` → `lifecycle_probes.out`.
//!
//! P1  `dict.get(unhashable)` **raises** `TypeError: unhashable type: 'list'`; it does
//!     not answer `None`. v1 never does this here (`grep '\.get(\[' capability.py` is
//!     empty — the probe legs read `provider.imap.port`, not `cfg.get(["imap","port"])`),
//!     so no ported path may either. Recorded because an earlier reading assumed it did.
//! P2  Python truthiness, which the submit ladder and the probe flags run on:
//!     `bool("0") == bool("false") == bool(" ") == True`, while `bool(0) == bool([])
//!     == bool({}) == bool(None) == False`. This is why `smtp_tls: false` from a JSON
//!     body means OFF and `smtp_tls: null` means ON in v1 (`str(None).lower()` is
//!     `"none"`, which is not in the off-list).
//! P3  `int()` of a string accepts surrounding whitespace (`" 8 "`, `"8\n"`, `"\t993"`)
//!     and a leading `+`, rejects `"8 8"` and `""`, and accepts underscores between
//!     digits (`"993_0"` → 9930). `int(993.0)` truncates. `int("137.0")` is a
//!     `ValueError`; `int(None)` is a `TypeError`.
//! P4  The table is Python data, not YAML: `providers.py` is a set of frozen
//!     dataclasses, so its ports are `int` and its tls flags are `bool` — P2's YAML
//!     booleans never apply to it.
//! P5  `str({"error": "no host"})` is `{'error': 'no host'}`, with single quotes: every
//!     v1 message that interpolates a dict renders Python's repr and not JSON.
//! P6  The provider table as v1 holds it: Google `imap.gmail.com:993` TLS,
//!     `smtp.gmail.com:465` TLS, `https://www.google.com/calendar/dav/{username}/user`,
//!     `https://www.googleapis.com/carddav/v1/principals/{username}/lists/default/`;
//!     Apple `imap.mail.me.com:993` TLS, `smtp.mail.me.com:587` **no** TLS,
//!     `https://caldav.icloud.com/` and `https://contacts.icloud.com/` — **no
//!     `{username}` in either**, so the substitution at `:296` is a no-op for Apple;
//!     Yahoo has CalDAV and no CardDAV; Outlook has neither.
//!     `build_custom_provider(imap_host=…, smtp_port=25)` answers `smtp = None`, which
//!     is why a submit with no `smtp_host` writes no SMTP rows at all (`:145-148`).
//! P7  `caldav.DAVClient(url, username, password)` **returns without opening a socket
//!     or authenticating anybody** — `principal()` is what raises. v1's CalDAV probe leg
//!     (`:184-196`) only builds the client, so the flag comes up on a wrong password.
//!     Probed against `dav.icloud.com` and against an unreachable `127.0.0.1:1`.
//! P8  Truthiness of the values a leg can hand back: `bool([]) == bool({}) == False`,
//!     `bool([{}]) == True` — an empty list of events is a dead leg for the `if new_wm`
//!     style test but not for `if client is not None`, which is what v1 actually uses.
//! P9  `datetime.fromisoformat("2026-12-11T20:15:00")` is **naive**, and converting a
//!     naive value to UTC reads it as local time (20:15 Malta → 19:15Z). No ported path
//!     parses a naive instant: the ingest window is built from `utc_now()`.
//! P10 `["caldav","imap"] == ["imap","caldav"]` is **False**: Python list equality is
//!     order-sensitive, so the order v1 appends probe results in is user-visible in the
//!     stored row. The port probes in `imap, caldav, carddav` order (`:163`, `:184`,
//!     `:198`) and writes in that order.
//! P11 `base.py` holds `_connected = False` and `is_connected()` returns it, so
//!     `ingest`'s gate (`capability.py:344`) and `monitor`'s (`:433`) are a plain flag
//!     that only `connect()` / `disconnect()` move. `monitor()` is a one-line delegate.
//! P12 `utils/data_utils.py:7-22` `parse_json_column(raw, default = [])`: falsy raw →
//!     default; non-str raw → returned as-is; unparseable → default. So `""`, `"imap"`,
//!     `"[]"`, `"{}"` all reach v1's `if not protocols:` gate as something falsy and
//!     `"[1, 2]"` reaches it as something truthy — see [`offers_protocol`].
//! P13 v1's CardDAV leg is the one leg whose verdict is *consumed*. The `None` that
//!     `carddav_handler.py:53-64` answers after a failed `principal()` is tested at
//!     `capability.py:204`, and that test decides whether `"carddav"` reaches `active`,
//!     which is written to `mail:protocols` (`:236`) and is what `connect()` reads back
//!     (`:253`). The CalDAV leg has nothing of the kind to fail on, because its client
//!     cannot fail (P7). Two different legs, two different rules — the CalDAV arm is
//!     ported as presence, the CardDAV arm as a probe.
//! P14 v1 holds three separate TLS rules and they do not reduce to one: the submit
//!     ladder's `not in ("0", "false", "no")` (`capability.py:129`, `:132`), the stored
//!     IMAP read's `!= "0"` (`:99`), and the stored SMTP read's `== "1"` (`:102`, `:460`).
//!     A stored `"false"` means TLS **on** under the second rule and TLS **off** under the
//!     first, which is why [`submit_flag`] and `connect.rs`'s reader stay apart.
//! P15 `int(self.load_credential(_K_IMAP_PORT) or "993")` (`capability.py:98`, and `"587"`
//!     at `:101`): `or` falls through on an *empty* row only, so a stored `"0"` is a
//!     non-empty string, is truthy, and really means port zero. Only a missing or blank
//!     row takes the default.
//!
//! # Divergences, stated rather than hidden
//!
//! Three, all of them seams, none of them silent. Each is repeated at its call site.
//!
//! 1. **The two DAV probe legs follow two different rules, as v1's do.**
//!    *CalDAV — presence, and that is v1's own answer, not a shortcut (accepted ruling).*
//!    `caldav_handler.open_client` (`caldav_handler.py:151-157`) is construct-and-return:
//!    caldav 3.7.0's `DAVClient(url, username, password, timeout=10)` opens **no socket**
//!    and authenticates nobody — re-probed on the shipped venv by the lane owner with
//!    `socket.socket.connect` spied around the constructor: zero connects; `principal()`
//!    is what raises (P7). So v1's flag genuinely comes up on a wrong password, and a
//!    live probe here would be *stricter* than what ships. [`MailInner::leg_live`] ports
//!    the presence rule and asserts no connection is attempted.
//!    *CardDAV — a real probe, asked of the seam (accepted ruling).* v1 does call
//!    `principal()` (`carddav_handler.py:53-64`), catches, logs and answers `None`, and
//!    that verdict decides the group's place in `active` (`capability.py:204`, P13). So
//!    this leg asks [`MailMonitor::probe`] rather than trusting the URL. What is
//!    documented instead is the *other* call site: `MailMonitor::sync` (`carddav.rs:633`)
//!    opens, discards the verdict and answers `Value::Null` — which is v1's monitor leg
//!    (`capability.py:421-431`) behaving as v1 does, not the probe leg's business.
//!    `CarddavContacts` now answers it for real (`carddav.rs`, the one-liner below):
//!    `probe` returns `Some(open(…))`, so a refused server drops the flag the way v1's
//!    does. The trait default stays `None` for every other implementor — a door that
//!    cannot answer must not be read as a door that refused.
//! 2. **`ingest`'s third leg reads, it does not open.** v1's carddav leg opens a session
//!    and calls `sync_contacts` (`:391-401`); the only seam that opens one is
//!    `MailMonitor::sync`, which also indexes, and v1's ingest leg indexes nothing. So
//!    the leg goes through `ContactSource::profiles()`, which reads through the session
//!    the implementor holds: a capability that has never run its monitor leg contributes
//!    no contacts on its first ingest, where v1 would have fetched them. The items
//!    themselves are identical — `profiles()` *is* `sync_contacts`' output
//!    (`carddav.rs:617-624`).
//! 3. **The three legs each report a value where v1 raised.** v1 wraps every leg in
//!    `except Exception: logger.exception(…)`; the seams answer `{"error": …}`, so each
//!    leg tests its own answer and calls [`report`]. One consequence is real: a stored
//!    `mail:protocols` row that parses to a number makes Python raise a `TypeError` out
//!    of `connect()` itself, and `AbstractCapability::connect` returns `bool` — there is
//!    no channel for it. The port reports the row and brings no protocol up, which is
//!    the same visible outcome without the traceback ([`offers_protocol`]).
//!
//! Also dropped, on purpose: v1's `logger.info` success lines (`"IMAP connected."` and
//! the three `probe: OK` lines). `laravel::report` is an error channel and everything
//! those lines say is already a flag.
//!
//! Recorded and **not** ported, because there is nothing here to port it onto: v1's
//! CalDAV arm opens with `if not _CALDAV_AVAILABLE: raise
//! RuntimeError(_ERR_CALDAV_NOT_INSTALLED)` (`caldav_handler.py:152-153`, the flag from
//! its `try: import caldav` at `:88-91`, the text at `:118`). v2 has no import-time
//! availability test — the DAV client is compiled in — so that `except`/raise path is
//! unreachable here and no string of v1's is lost by its absence. The *live* half of the
//! same arm is ported byte-faithful: a probe that fails leaves the group out of `active`,
//! and when every leg fails, `configure()` wipes the account and says
//! `[mail] All protocol probes failed for '<email>'. Check credentials and ensure app
//! passwords are enabled.` (`capability.py:228-235`).
//!
//! # The `{username}` splice is one function, not ten
//!
//! v1 substitutes the account address at ten sites (`capability.py:152`, `:157`, `:185`,
//! `:199`, `:296`, `:309`, `:381`, `:393`, `:423`, `:489`) and the built-in rows ship the
//! token literally in both DAV URLs (`providers.py:49`, `:51`, and iCloud's `:61`), so an
//! un-substituted URL is a 404 on the wire. `connect.rs` owns the read side of that rule
//! (`with_account` at `connect.rs:97`, applied by `resolve_with` at `:134`); this file owns
//! the write side through [`account_url`] and splices the token nowhere else. No call site
//! in this file writes `.replace(PLACEHOLDER_USERNAME, …)` by hand.
//!
//! # Seam patch requests (closed files, applied by the lane owner)
//!
//! Both are one method each; neither changes a signature that exists today.
//!
//! 1. `carddav.rs`, inside `impl MailMonitor for CarddavContacts` — makes the CardDAV
//!    probe verdict real. **Applied by the lane owner**, recorded here so the trait
//!    default and the caller keep their reason for existing:
//!    ```text
//!    /// v1 `open_client` (`carddav_handler.py:53-66`): the principal PROPFIND *is* the
//!    /// credential check, and its failure is the verdict `capability.py:204` consumes.
//!    fn probe(&self, url: &str, username: &str, password: &str) -> Option<bool> {
//!        Some(self.open(url, username, password))
//!    }
//!    ```
//!    `CarddavContacts::open` (`carddav.rs:423-434`) already issues exactly v1's probe —
//!    `principal_url` (`dav.rs:395-404`) sends a real PROPFIND — so nothing else is needed.
//! 2. `ports.rs`, `CalendarStore` (`ports.rs:443-465`): an `open`/`probe` and an
//!    ingest-shaped call. Their absence is why the CalDAV legs are what they are; the
//!    presence rule is right for CalDAV anyway (P7), so this is about the ingest walk
//!    (divergence 5 in the list below), not about the probe.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde_json::{Map, Value};

use crate::agent::capability::{
    AbstractCapability, CapabilityConfigError, ConnectionState, CredentialStore, Handler,
    ManifestCache, ManifestSource, ToolHandler,
};
use crate::capabilities::base::CapabilityCommon;
use crate::capabilities::contact_resolver::{ContactIndex, index_person};
use crate::capabilities::ports::{
    CalendarStore, ContactSource, EmailTriage, EventDraft, ImapMail, ImapSession, MailTransport,
    SearchCriterion,
};

use super::imap_session::ImapHandler;
use super::imap_wire::SEARCH_LIMIT;
use super::providers::{CustomMail, UnifiedProvider, discover_provider};
use crate::services::locale::utc_now;
use laravel::time::Timestamp;

// ---------------------------------------------------------------------------
// Credential keys — v1's unified mail namespace (`capability.py:33-57`)
// ---------------------------------------------------------------------------

/// v1 `_MANIFEST_PATH` (`capability.py:27`).
pub const MANIFEST: &str = "mail_capability/manifest.yaml";

/// v1 `_PLACEHOLDER_USERNAME` (`capability.py:33`): the DAV urls are templates.
/// Substitute it with [`account_url`] — never with a literal `replace` at a call site.
pub const PLACEHOLDER_USERNAME: &str = "{username}";
/// v1 `_K_EMAIL` (`:44`).
pub const KEY_EMAIL: &str = "mail:email";
/// v1 `_K_PASSWORD` (`:45`).
pub const KEY_PASSWORD: &str = "mail:password";
/// v1 `_K_PROVIDER` (`:46`).
pub const KEY_PROVIDER: &str = "mail:provider_name";
/// v1 `_K_IMAP_HOST` (`:47`).
pub const KEY_IMAP_HOST: &str = "mail:imap_host";
/// v1 `_K_IMAP_PORT` (`:48`).
pub const KEY_IMAP_PORT: &str = "mail:imap_port";
/// v1 `_K_IMAP_TLS` (`:49`).
pub const KEY_IMAP_TLS: &str = "mail:imap_tls";
/// v1 `_K_SMTP_HOST` (`:50`).
pub const KEY_SMTP_HOST: &str = "mail:smtp_host";
/// v1 `_K_SMTP_PORT` (`:51`).
pub const KEY_SMTP_PORT: &str = "mail:smtp_port";
/// v1 `_K_SMTP_TLS` (`:52`).
pub const KEY_SMTP_TLS: &str = "mail:smtp_tls";
/// v1 `_K_CALDAV_URL` (`:53`).
pub const KEY_CALDAV_URL: &str = "mail:caldav_url";
/// v1 `_K_CARDDAV_URL` (`:54`).
pub const KEY_CARDDAV_URL: &str = "mail:carddav_url";
/// v1 `_K_PROTOCOLS` (`:55`): the JSON list of protocols that survived probing.
pub const KEY_PROTOCOLS: &str = "mail:protocols";
/// v1 `_K_IMAP_WATERMARK` (`:56`), the alias `_K_WATERMARK` (`:57`) is the same
/// string: one key, both names, and the port keeps one constant for it.
pub const KEY_WATERMARK: &str = "mail:imap_watermark";

// ---------------------------------------------------------------------------
// Error wording — v1's, verbatim, because it reaches the model
// ---------------------------------------------------------------------------

/// v1 `_ERR_IMAP_NOT_CONNECTED` (`capability.py:34`).
pub const ERR_IMAP_NOT_CONNECTED: &str = "Mail (IMAP) not connected.";
/// v1 `_ERR_CALDAV_NOT_CONNECTED` (`:35`).
pub const ERR_CALDAV_NOT_CONNECTED: &str = "Mail (CalDAV) not connected.";
/// v1 `_ERR_CALDAV_OPEN_FAILED` (`:36`).
pub const ERR_CALDAV_OPEN_FAILED: &str = "Failed to open CalDAV connection.";
/// v1's CardDAV equivalent, written inline twice (`:631`, `:636`) rather than
/// named alongside the other three.
pub const ERR_CARDDAV_NOT_CONNECTED: &str = "Mail (CardDAV) not connected.";
/// v1 `_run_imap`'s second return (`:503`), when `open_client` answers `None`.
pub const ERR_IMAP_OPEN_FAILED: &str = "Failed to open IMAP connection.";
/// v1 `_open_imap_client` (`:473`), raised out of `_run_imap`'s `except`.
pub const ERR_IMAP_UNAVAILABLE: &str = "IMAP not available for this provider.";
/// v1 `_open_caldav_client` (`:487`), raised out of `_run_caldav`'s `except`.
pub const ERR_CALDAV_UNAVAILABLE: &str = "CalDAV not available for this provider.";
/// v1 `_load_smtp_creds` (`:455`), raised out of the three send handlers.
pub const ERR_SMTP_UNCONFIGURED: &str = "SMTP not configured for this provider.";
/// v1 `_th_reply_email` (`:549`).
pub const ERR_UID_REPLY: &str = "uid is required for reply";
/// v1 `_th_forward_email` (`:591`).
pub const ERR_UID_FORWARD: &str = "uid is required for forward";
/// v1 `_th_forward_email` (`:595`).
pub const ERR_TO_FORWARD: &str = "to is required for forward";
/// v1 `configure` (`:222`, `:224`).
pub const ERR_EMAIL_REQUIRED: &str = "[mail] configure(): 'email' is required.";
/// v1 `configure` (`:224`).
pub const ERR_PASSWORD_REQUIRED: &str = "[mail] configure(): 'password' is required.";

// ---------------------------------------------------------------------------
// Numbers
// ---------------------------------------------------------------------------

/// v1 `caldav_handler._DEFAULT_PAST_DAYS` (`caldav_handler.py:24`) — how far back the
/// CalDAV ingest leg reaches. Not the list tool's window, which is [`moment`] plus
/// [`EVENT_DEFAULT_FUTURE_DAYS`].
pub const INGEST_PAST_DAYS: i64 = 30;
/// v1 `caldav_handler._DEFAULT_FUTURE_DAYS` (`:25`), the forward half of the same
/// window. Both are 30, and v1 keeps them as two names, so the port does too.
pub const INGEST_FUTURE_DAYS: i64 = 30;

/// v1 `_do_monitor`'s throttle (`capability.py:444`): the CardDAV sync runs on
/// every twelfth cycle, not every cycle.
pub const MONITOR_EVERY_CYCLES: u64 = 12;
/// v1 `carddav_handler.list_contacts`'s `min(int(limit, 50))` with a default of
/// 20 (`:192`), clamped at this layer because the [`ContactSource`] seam takes no
/// limit.
pub const CONTACT_DEFAULT_LIMIT: usize = 20;
/// See [`CONTACT_DEFAULT_LIMIT`].
pub const CONTACT_MAX_LIMIT: usize = 50;

/// v1 caldav_handler `_LIST_DEFAULT_FUTURE_DAYS` — the end of a window that was
/// not given one, and not `_DEFAULT_FUTURE_DAYS = 30`, which is the ingest default.
pub const EVENT_DEFAULT_FUTURE_DAYS: u64 = 7;
/// v1 `caldav_handler._LIST_DEFAULT_LIMIT` (`:110`), clamped here for the same
/// reason: [`CalendarStore::list`] carries a window and no limit.
pub const EVENT_DEFAULT_LIMIT: usize = 50;
/// v1 `caldav_handler._LIST_MAX_LIMIT` (`:111`).
pub const EVENT_MAX_LIMIT: usize = 200;

/// The source string v1 stamps on the contact index from each leg
/// (`imap_handler.py:318` `source="imap"`, `caldav_handler.py:210`
/// `source="caldav"`, `carddav_handler.py:200` `source="carddav"`).
pub const SOURCE_IMAP: &str = "imap";
/// See [`SOURCE_IMAP`].
pub const SOURCE_CARDDAV: &str = "carddav";

/// v1's `{"error": str(exc)}` — the shape every handler falls back to
/// (`capability.py:516,545,646`), and the ruling at this layer for a
/// [`MailError`]: its `Display` is the text, as `imap_session.rs:1123-1156`
/// already does for the five frozen session methods.
fn error<S: Into<String>>(reason: S) -> Value {
    let mut body = Map::new();
    body.insert("error".to_string(), Value::String(reason.into()));
    Value::Object(body)
}

/// v1's `%s` in every `logger.exception("[mail] ingest() X: %s", exc)` — the text of
/// the failure, which in v2 arrives as the `error` string of a seam answer.
fn reason_of(value: &Value) -> String {
    value
        .get("error")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

/// v1's `logger.warning` / `logger.exception` on the paths where a leg was tried and
/// did not answer. The port has no logger of its own — no `log::` or `tracing::` call
/// exists anywhere under `mail/`, a finding `carddav.rs:284` records for the same
/// reason — so `laravel::report` is the one channel that reaches an operator, and it
/// takes an error. v1's `logger.info("… probe: OK")` / `"… connected."` lines have no
/// counterpart here: they say nothing a flag does not already say, and inventing an
/// error object to carry a success would be worse than dropping the line. Divergence,
/// recorded rather than hidden.
fn report<S: Into<String>>(message: S) {
    laravel::report(laravel::Error::msg(message));
}

// ---------------------------------------------------------------------------
// Protocol flags — v1's three `_…_ok` booleans (`capability.py:71-73`)
// ---------------------------------------------------------------------------

/// v1 keeps three independent booleans, because one account can serve mail and
/// calendar but no contacts, and `get_tools` (`:1033-1045`) advertises per
/// protocol. The methods take `&self`, so they are atomics rather than fields.
#[derive(Default)]
struct ProtocolFlags {
    imap: AtomicBool,
    caldav: AtomicBool,
    carddav: AtomicBool,
}

impl ProtocolFlags {
    fn set(&self, imap: bool, caldav: bool, carddav: bool) {
        self.imap.store(imap, Ordering::Relaxed);
        self.caldav.store(caldav, Ordering::Relaxed);
        self.carddav.store(carddav, Ordering::Relaxed);
    }

    fn clear(&self) {
        self.set(false, false, false);
    }

    fn imap(&self) -> bool {
        self.imap.load(Ordering::Relaxed)
    }

    fn caldav(&self) -> bool {
        self.caldav.load(Ordering::Relaxed)
    }

    fn carddav(&self) -> bool {
        self.carddav.load(Ordering::Relaxed)
    }

    /// v1's `if self._imap_ok:` / `_caldav_ok` / `_carddav_ok` gates
    /// (`capability.py:1035-1043`). The flags are atomics, not a struct with a
    /// `kind` field, so the gate is one lookup per group.
    fn active(&self, group: ToolGroup) -> bool {
        match group {
            ToolGroup::Imap => self.imap(),
            ToolGroup::CalDav => self.caldav(),
            ToolGroup::CardDav => self.carddav(),
        }
    }
}

// ---------------------------------------------------------------------------
// The ingest handover
// ---------------------------------------------------------------------------

/// The IMAP leg of v1's `ingest` (`capability.py:354-377`).
///
/// This exists because the frozen [`crate::capabilities::ports::ImapSession`]
/// seam has no ingest method (`ports.rs:284-295`): the watermark walk is
/// [`ImapHandler::ingest`], an inherent method on the concrete handler
/// (`imap_session.rs:1078`), and the seam's `search` is capped at
/// [`SEARCH_LIMIT`](super::imap_wire::SEARCH_LIMIT) — an ingest list run through
/// it would drop UIDs and freeze the watermark, which is the defect
/// `imap_wire.rs:293-305` records. The capability therefore asks for this trait.
/// The impl below is three lines; when `fn ingest(&self, watermark: Option<i64>)
/// -> Value` lands on `ImapSession` the trait, the impl and the field go away and
/// `with_ingest` calls the seam instead.
pub trait MailIngest: Send + Sync {
    /// v1 `ImapHandler.ingest(client, watermark)` (`imap_handler.py:286-306`),
    /// as `{emails, watermark}`; a failure arrives as `{"error": …}` because the
    /// seam has one [`Value`] to answer with (`imap_session.rs:1072-1077`).
    fn ingest_mail(&self, watermark: Option<i64>) -> Value;
}

impl MailIngest for ImapHandler {
    fn ingest_mail(&self, watermark: Option<i64>) -> Value {
        match self.ingest(watermark) {
            Ok(items) => items,
            Err(failure) => error(failure.to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// The capability
// ---------------------------------------------------------------------------

/// The collaborators `MailCapability` is wired against — the five mail seams of
/// [`crate::capabilities::ports`] plus the contact index v1 feeds from two of
/// them, and the [`MailIngest`] handover above.
pub struct MailSeams {
    pub imap: Arc<dyn ImapMail>,
    pub ingest: Arc<dyn MailIngest>,
    /// The half of v1's `_th_send_email` ladder that `MailTransport` cannot
    /// express yet — see [`MailSender`].
    pub sender: Arc<dyn MailSender>,
    /// The leg behind v1's 12-cycle throttle (`capability.py:444`).
    pub monitor: Arc<dyn MailMonitor>,
    pub transport: Arc<dyn MailTransport>,
    pub calendar: Arc<dyn CalendarStore>,
    pub contacts: Arc<dyn ContactSource>,
    pub triage: Arc<dyn EmailTriage>,
    pub index: Arc<dyn ContactIndex>,
}

/// v1's `MailCapability(AbstractCapability)` (`capability.py:64`).
pub struct MailCapability {
    inner: Arc<MailInner>,
}

pub struct MailInner {
    /// v1's inherited state: manifest path, `_connected`, the credential store
    /// and the manifest source.
    common: CapabilityCommon,
    vault: Arc<dyn CredentialStore>,
    seams: MailSeams,
    protocols: ProtocolFlags,
    /// v1 `self._cycle_count` (`capability.py:74`), the monitor throttle.
    cycle: AtomicU64,
}

impl MailInner {
    /// v1's `self.load_credential(k)` as the handlers and the lifecycle use it: a
    /// locked vault reads as absent (`base.py:150-178`), which is the same thing an
    /// unreadable row does.
    fn credential(&self, key: &str) -> Option<String> {
        crate::agent::capability::load_credential("mail", self.vault.as_ref(), key)
            .unwrap_or_default()
    }
}

impl MailCapability {
    /// The seams are captured here the way every other package's are
    /// (`capabilities/mod.rs:105-135`), because v1 reaches them through module
    /// imports and Rust has no importlib.
    #[must_use]
    pub fn new(
        seams: MailSeams,
        credentials: Arc<dyn CredentialStore>,
        manifests: Arc<dyn ManifestSource>,
    ) -> Self {
        Self {
            inner: Arc::new(MailInner {
                common: CapabilityCommon::new(MANIFEST, Arc::clone(&credentials), manifests),
                vault: credentials,
                seams,
                protocols: ProtocolFlags::default(),
                cycle: AtomicU64::new(0),
            }),
        }
    }

    /// v1 `self.delete_credentials()` (`base.py:181-198` through `capability.py:231`,
    /// `:241`, `:336`): every row under the `mail` id, keeping nothing, and a row that
    /// will not go is logged and swallowed (`agent/capability.rs:324-334`) rather than
    /// turning a refused setup into a second error.
    fn wipe_credentials(&self) {
        self.delete_credentials(self.inner.vault.as_ref(), &[]);
    }
}

// ---------------------------------------------------------------------------
// Lifecycle — v1's credential ladder (`capability.py:111-244`)
// ---------------------------------------------------------------------------

/// v1's IMAP wire name (`capability.py:177`, read back at `:275`).
const PROTO_IMAP: &str = "imap";
/// v1's CalDAV wire name (`:191`, `:295`).
const PROTO_CALDAV: &str = "caldav";
/// v1's CardDAV wire name (`:205`, `:308`).
const PROTO_CARDDAV: &str = "carddav";

/// v1's `int(credentials.get("imap_port", 993))` (`capability.py:128`) — the *submit*
/// default, taken when the key is **absent**. P15: the stored read at `:98` is a
/// different rule (`int(load(...) or "993")`) and a stored `"0"` means port zero there;
/// an empty submit string means neither, and dies in `int()`'s words.
const DEFAULT_IMAP_PORT: u16 = 993;
/// v1's `int(credentials.get("smtp_port", 587))` (`:131`), the same default
/// `_load_smtp_creds` uses on the stored path (`:459`, `capability.rs::smtp_creds`).
const DEFAULT_SMTP_PORT: u16 = 587;
/// v1's `("0", "false", "no")`, the spellings that turn a TLS flag off (`:129`, `:132`).
const OFF_FLAGS: [&str; 3] = ["0", "false", "no"];

impl ToolGroup {
    /// The order v1 probes the protocols in (`capability.py:163`, `:184`, `:198`),
    /// which is the order `json.dumps` writes them to `mail:protocols` (`:237`) and
    /// therefore the order a stored list reads back in.
    const PROBED: [ToolGroup; 3] = [ToolGroup::Imap, ToolGroup::CalDav, ToolGroup::CardDav];

    /// The name this group's protocol carries inside `mail:protocols`.
    fn wire(self) -> &'static str {
        match self {
            ToolGroup::Imap => PROTO_IMAP,
            ToolGroup::CalDav => PROTO_CALDAV,
            ToolGroup::CardDav => PROTO_CARDDAV,
        }
    }

    /// The vault key this group's endpoint is stored under, for the two legs whose
    /// offer is a URL rather than a host (`capability.py:53`, `:54`).
    fn url_key(self) -> Option<&'static str> {
        match self {
            ToolGroup::CalDav => Some(KEY_CALDAV_URL),
            ToolGroup::CardDav => Some(KEY_CARDDAV_URL),
            ToolGroup::Imap => None,
        }
    }
}

/// v1's `str(value)` (`capability.py:143`, `:147`), because the two places
/// the submit dict is coerced go through `str()` and `int()` and not through JSON.
/// `None`, `True` and `False` are Python's spellings, not JSON's; a number prints as
/// it came in; a list or dict falls back to its JSON text, where v1 would write
/// Python's repr with single quotes — unreachable here, since no caller submits a
/// collection for a host, a port or a TLS flag.
fn py_text(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(flag) => if *flag { "True" } else { "False" }.to_string(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// v1's `type(x).__name__`, for the two exception texts `int()` raises (P2).
fn py_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(row) if row.is_i64() || row.is_u64() => "int",
        Value::Number(_) => "float",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// v1's truthiness, which is what `or` and `if x:` test (`capability.py:117`, `:141`,
/// `:221`): an empty string, a null, a zero, a `false`, an empty list and an empty
/// dict are all false, so a present-but-empty key falls through to the next one.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(row) => row.as_f64().is_none_or(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(rows) => !rows.is_empty(),
    }
}

/// The one place this file turns a DAV URL template into a URL: v1's
/// `url.replace(_PLACEHOLDER_USERNAME, email)`, which the shipped code writes at ten
/// sites (`capability.py:152`, `:157`, `:185`, `:199`, `:296`, `:309`, `:381`, `:393`,
/// `:423`, `:489`), all doing the identical thing to a CalDAV or a CardDAV URL.
///
/// The rule matters because the built-in rows ship the token **literally**
/// (`providers.py:49`, `:51`, and iCloud's `:61`): a Gmail calendar or contacts request
/// that skips this step goes out with `{username}` in the path and answers 404. Apple is
/// the counter-case that keeps it a substitution and not a join — neither of its URLs
/// carries the token (P6), so this is a no-op there.
///
/// The repo's owner of this rule is `connect.rs`'s private `with_account` (`:97`), applied
/// by `VaultImap::resolve_with` (`:134`). This file cannot call it: `with_account` is
/// private, `connect.rs` is closed to this lane, and the seams hand this layer an
/// `Arc<dyn ImapMail>` (`ports.rs:386-388`) rather than the concrete type. So the patch
/// requested in the module header — make `with_account` `pub`, import it here, delete this
/// function — collapses the repo to one splice site. Until then the token is spliced
/// **here and nowhere else**: no call site in this file writes `replace(PLACEHOLDER…`.
fn account_url(url: Option<String>, account: &str) -> Option<String> {
    url.map(|row| row.replace(PLACEHOLDER_USERNAME, account))
}

/// v1's `a or b or …` chain over submit keys (`:219` picks `email` then `username`),
/// returning the first **truthy** value rather than the first present one.
fn first_truthy<'a>(source: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|key| source.get(*key))
        .find(|value| truthy(value))
}

/// The same chain as [`first_truthy`], read as text and `strip()`ped, which is how v1
/// takes an address, a host or a URL out of the submit dict (`:118`, `:141`, `:143`).
fn submit_text(source: &Map<String, Value>, keys: &[&str]) -> String {
    first_truthy(source, keys)
        .map(|value| py_text(value).trim().to_string())
        .unwrap_or_default()
}

/// v1's `(cast(str, credentials.get(key)) or "").strip() or None` (`:143`, `:155`,
/// `:157`): blank, absent and null all mean "not offered".
fn submit_url(source: &Map<String, Value>, key: &str) -> Option<String> {
    let text = submit_text(source, &[key]);
    (!text.is_empty()).then_some(text)
}

/// v1's `str(credentials.get(key, default)).lower() not in ("0", "false", "no")`
/// (`capability.py:123`, `:125`, `:129`, `:132`). A present `null` is `"None"`, which
/// is **not** one of the three off-words, so it means TLS on — probed at P2.
///
/// **DO NOT TIDY THIS INTO ONE HELPER WITH THE STORED READER.** They are three rules in
/// v1 and two of them live in different files (P14): this one refuses `"0"`, `"false"`
/// and `"no"`; `connect.rs:167`'s read of a stored `imap_tls` is `as_deref() !=
/// Some("0")` (`capability.py:99`), where `"false"` means TLS **on**; and the stored
/// `smtp_tls` read at `connect.rs:170` is `== Some("1")` (`:102`, `:460`), where anything
/// but the single character `1` means TLS **off**. Merging this helper into either of
/// them silently turns TLS off for a stored `"false"` — which is what a pre-1.4
/// Google row reads as, and the failure is a plaintext :993 connection, not an error.
/// Kept apart on purpose, and pinned apart by `a_stored_false_and_a_submitted_false`.
fn submit_flag(source: &Map<String, Value>, key: &str, default: &str) -> bool {
    let text = match source.get(key) {
        Some(value) => py_text(value).to_lowercase(),
        None => default.to_string(),
    };
    !OFF_FLAGS.contains(&text.as_str())
}

/// v1's `int(credentials.get(key, default))` (`capability.py:148`, `:151`), with
/// Python's two ways of dying kept as the message rather than as a panic: a present
/// `null` raises `TypeError` and a non-numeric string raises `ValueError` (P2).
///
/// Two places the two languages part company, both noted rather than hidden: Python
/// accepts an underscore between digits (`"9_9_3"`) where this parses the usual
/// decimal form, and Python hands any `int` to imapclient, so a port outside
/// `0..=65535` reaches the socket and fails there; here it is clamped to the range
/// and reported, which fails the same probe for the same reason.
fn submit_port(
    source: &Map<String, Value>,
    key: &str,
    fallback: u16,
) -> Result<u16, CapabilityConfigError> {
    let Some(raw) = source.get(key) else {
        return Ok(fallback);
    };
    let whole = match raw {
        Value::Null => {
            return Err(CapabilityConfigError::new(
                "int() argument must be a string, a bytes-like object or a real number, not 'NoneType'"
                    .to_string(),
            ));
        }
        Value::Bool(flag) => {
            if *flag {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(row) => row.as_f64().unwrap_or_default().trunc(),
        Value::String(text) => match text.trim().parse::<i64>() {
            Ok(parsed) => parsed as f64,
            Err(_) => {
                return Err(CapabilityConfigError::new(format!(
                    "invalid literal for int() with base 10: '{text}'"
                )));
            }
        },
        other => {
            return Err(CapabilityConfigError::new(format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                py_type_name(other)
            )));
        }
    };
    if whole < 0.0 {
        report(format!(
            "[mail] configure(): {key} {whole} is not a port; using 0"
        ));
        return Ok(0);
    }
    if whole > f64::from(u16::MAX) {
        report(format!(
            "[mail] configure(): {key} {whole} is not a port; using {}",
            u16::MAX
        ));
        return Ok(u16::MAX);
    }
    // Both bounds are tested before the narrowing, so `try_from` is the only way out
    // and a float port is `int()`-truncated exactly as Python truncates it.
    let whole = whole.clamp(0.0, f64::from(u16::MAX));
    // The clamp above is the check: `whole` is now `0.0..=65535.0` with any fraction
    // already truncated, so this is a narrowing of an in-range value and not a cast
    // that can wrap.
    Ok(whole as u16)
}

/// v1 `_resolve_or_build_provider` (`capability.py:111-135`): the table first, then a
/// custom provider built from what the caller submitted — never from the vault, which
/// is `_resolve_provider`'s job (`:87-105`, ported at `connect.rs:134`).
///
/// The table row is returned **as stored**, placeholder and all (`:112-114`): v1
/// substitutes `{username}` later, at persist time (`:152`, `:157`) and at every use
/// site (`:185`, `:199`, `:296`, `:309`, `:381`, `:393`, `:423`, `:489`), so the
/// template is what the credential rows are built from.
fn provider_from_submit(
    email: &str,
    credentials: &Map<String, Value>,
) -> Result<UnifiedProvider, CapabilityConfigError> {
    if let Some(found) = discover_provider(email) {
        return Ok(found.clone());
    }
    let imap_host = submit_text(credentials, &["imap_host"]);
    if imap_host.is_empty() {
        return Err(unsupported_provider(email));
    }
    Ok(CustomMail {
        imap_host: Some(imap_host),
        imap_port: submit_port(credentials, "imap_port", DEFAULT_IMAP_PORT)?,
        imap_tls: submit_flag(credentials, "imap_tls", "1"),
        smtp_host: submit_url(credentials, "smtp_host"),
        smtp_port: submit_port(credentials, "smtp_port", DEFAULT_SMTP_PORT)?,
        smtp_tls: submit_flag(credentials, "smtp_tls", "0"),
        caldav_url: submit_url(credentials, "caldav_url"),
        carddav_url: submit_url(credentials, "carddav_url"),
    }
    .build())
}

/// v1 `json.dumps(active_protocols)` (`capability.py:237`), by hand because the two
/// spellings differ in one byte: `json.dumps` writes `["imap", "caldav"]` with a space
/// after every comma, `serde_json::to_string` does not. The stored value is a
/// user-visible row, so it is written the way v1 writes it (P2). A hand-built blob is
/// also why no new dependency is needed for a list of three known strings.
fn protocols_blob(names: &[&'static str]) -> String {
    let rows = names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<String>>()
        .join(", ");
    format!("[{rows}]")
}

/// v1 `parse_json_column(protocols_raw, default = [])` (`capability.py:259`,
/// `utils/data_utils.py:7-22`, P12) read through the gate at `:261`. `None` is v1's
/// falsy answer — no row, an empty row, unparseable, `[]`, `{}`, `null`, `false`, `0`
/// — and every one of them refuses the connect before a single flag is touched.
/// Anything else is handed on **as parsed**, because the three legs then ask Python's
/// `in` of that value and its meaning depends on the shape; see [`offers_protocol`].
fn stored_protocols(raw: Option<String>) -> Option<Value> {
    let raw = raw.filter(|text| !text.is_empty())?;
    serde_json::from_str::<Value>(&raw).ok().filter(truthy)
}

/// v1's `"imap" in protocols` (`capability.py:275`, `:295`, `:308`) where `protocols`
/// is whatever came back from the row. P10: membership is not the same operation on
/// every shape, and v1 has only ever written a list, so the other three arms exist for
/// the row a hand-edited database leaves behind.
///
/// A number or a bool is where the two languages cannot meet: Python raises
/// `TypeError: argument of type 'int' is not iterable` out of `connect()` itself, and
/// the seam's `bool` return has no channel for an exception (see the module header).
/// The port reports it and treats the leg as absent, which is the same visible outcome
/// — no protocol comes up — one log line short of a traceback.
fn offers_protocol(stored: &Value, name: &str) -> bool {
    match stored {
        Value::Array(rows) => rows.iter().any(|row| row.as_str() == Some(name)),
        Value::Object(rows) => rows.contains_key(name),
        Value::String(text) => text.contains(name),
        other => {
            report(format!(
                "[mail] connect(): mail:protocols holds {other}, which names no protocol"
            ));
            false
        }
    }
}

/// v1 `configure`'s third `ValueError` (`capability.py:118-121`), the one text in the
/// ladder that names the providers it knows about.
fn unsupported_provider(email: &str) -> CapabilityConfigError {
    CapabilityConfigError::new(format!(
        "[mail] Unsupported provider for '{email}'. Supported: Google, Apple, Yahoo, Outlook. For custom servers, pass imap_host."
    ))
}

/// v1 `configure`'s fourth `ValueError` (`capability.py:232-235`).
fn all_probes_failed(email: &str) -> CapabilityConfigError {
    CapabilityConfigError::new(format!(
        "[mail] All protocol probes failed for '{email}'. Check credentials and ensure app passwords are enabled."
    ))
}

/// v1 `configure`'s fifth `ValueError` (`capability.py:242-244`).
fn post_connect_failed(email: &str) -> CapabilityConfigError {
    CapabilityConfigError::new(format!(
        "[mail] Post-configure connect() failed for '{email}'."
    ))
}

impl MailInner {
    /// v1 `self.store_credential(k, v)` (`base.py:110-144`), which lets a vault
    /// failure escape: `configure` propagates it, and v2 answers it as the config
    /// error the caller already knows how to print (`agent/capability.rs:277-288`).
    fn put(&self, key: &str, value: &str) -> Result<(), CapabilityConfigError> {
        crate::agent::capability::store_credential("mail", self.vault.as_ref(), key, value)
            .map_err(CapabilityConfigError::from)
    }

    /// v1 `_persist_provider_credentials` (`capability.py:137-158`), in v1's write
    /// order — address, password, provider name, then the IMAP triple, the SMTP
    /// triple, and the two URLs with `{username}` already replaced (`:152`, `:157`).
    /// A provider with no SMTP endpoint writes no SMTP row at all, which is what
    /// later makes `smtp_creds` answer v1's `SMTP not configured…` (`:455`).
    fn persist_provider(
        &self,
        email: &str,
        password: &str,
        provider: &UnifiedProvider,
    ) -> Result<(), CapabilityConfigError> {
        self.put(KEY_EMAIL, email)?;
        self.put(KEY_PASSWORD, password)?;
        self.put(KEY_PROVIDER, &provider.name)?;
        if let Some(imap) = provider.imap.as_ref() {
            self.put(KEY_IMAP_HOST, &imap.host)?;
            self.put(KEY_IMAP_PORT, &imap.port.to_string())?;
            self.put(KEY_IMAP_TLS, if imap.tls { "1" } else { "0" })?;
        }
        if let Some(smtp) = provider.smtp.as_ref() {
            self.put(KEY_SMTP_HOST, &smtp.host)?;
            self.put(KEY_SMTP_PORT, &smtp.port.to_string())?;
            self.put(KEY_SMTP_TLS, if smtp.tls { "1" } else { "0" })?;
        }
        // v1 substitutes *before* it stores (`:152`, `:157`), so the row on disk is final
        // and `connect()`'s later substitution at `:296`/`:309` is a no-op on anything this
        // function wrote — it only bites on a row left behind by an older version. Both
        // sites go through [`account_url`]; neither splices the token by hand.
        if let Some(url) = account_url(provider.caldav_url.clone(), email) {
            self.put(KEY_CALDAV_URL, &url)?;
        }
        if let Some(url) = account_url(provider.carddav_url.clone(), email) {
            self.put(KEY_CARDDAV_URL, &url)?;
        }
        Ok(())
    }

    /// v1's `_resolve_provider(email) is None` test (`capability.py:266-269`,
    /// `:350-352`, `:441-442`) without re-porting the ladder it comes out of.
    ///
    /// Divergence of door, not of meaning, and deliberate: `connect.rs:134` already
    /// ports `_resolve_provider` as `VaultImap::resolve_with`, but that is an inherent
    /// method on a concrete type and [`MailSeams`] hands this layer an
    /// `Arc<dyn ImapMail>` (`ports.rs:378-380`), which exposes `open` and nothing
    /// else. Reaching the object would mean downcasting a trait object or adding a
    /// field to a frozen struct, so the lifecycle takes the one thing v1 uses the
    /// object for — the presence test, which is `discover_provider` missing the
    /// domain and no stored host (`:88-96`) — and reads the rest from the rows
    /// `_persist_provider_credentials` wrote from that same object.
    fn provider_resolves(&self, email: &str) -> bool {
        discover_provider(email).is_some()
            || self
                .credential(KEY_IMAP_HOST)
                .is_some_and(|host| !host.is_empty())
    }

    /// The CalDAV or CardDAV root v1 resolves for an address (`capability.py:88-105`
    /// then `:296`, `:309`, `:381`, `:393`, `:423`, `:489`): the table row when the
    /// domain is known, the stored row otherwise, and `{username}` replaced in both
    /// cases. An empty stored row is v1's falsy string, so it offers nothing.
    fn dav_url(&self, group: ToolGroup, email: &str) -> Option<String> {
        let key = group.url_key()?;
        let table = match group {
            ToolGroup::CalDav => discover_provider(email).and_then(|row| row.caldav_url.clone()),
            ToolGroup::CardDav => discover_provider(email).and_then(|row| row.carddav_url.clone()),
            ToolGroup::Imap => None,
        };
        // The table row is read from `providers.rs` here rather than through
        // `resolve_with`, because this layer holds `Arc<dyn ImapMail>` and not the
        // concrete type — so the substitution is this layer's job, done by the same one
        // helper the write path uses. On a stored row it is a no-op, since
        // [`MailInner::persist_provider`] already wrote the final URL.
        account_url(
            table
                .or_else(|| self.credential(key))
                .filter(|url| !url.is_empty()),
            email,
        )
    }

    /// The one probe ladder behind both v1 copies of it — `_probe_protocols`
    /// (`capability.py:160-217`) during configure and the three legs of `connect`
    /// (`:274-325`) on every later start, which in Python are the same three blocks
    /// written out twice and differ in exactly two ways: `connect` also gates each
    /// leg on the stored list, and writes flags instead of returning names. Both
    /// differences are arguments here, so the legs are written once.
    ///
    /// `only` is that stored list, `None` for the configure pass, which probes
    /// everything the provider offers and stores what answers.
    ///
    /// The IMAP leg is the real one: `ImapMail::open` (`ports.rs:379`,
    /// `connect.rs:239-260`) resolves the provider, connects and logs in, which is v1's
    /// `open_client(host, port, tls, email, password)` (`:165-171`) — the vault rows it
    /// reads are the ones `_persist_provider_credentials` wrote moments earlier, so the
    /// leg reaches the same endpoint by the only door this layer is given. The v1 probe
    /// then calls `client.logout()` (`:169-172`); `ImapSession` has no logout method
    /// (`ports.rs:364-374`), so the session box is dropped instead and the socket
    /// closes without the IMAP `LOGOUT` line. Noted at the call site and here.
    fn probe(&self, email: &str, only: Option<&Value>) -> Vec<&'static str> {
        let mut live: Vec<&'static str> = Vec::new();
        for group in ToolGroup::PROBED {
            let name = group.wire();
            if only.is_some_and(|stored| !offers_protocol(stored, name)) {
                continue;
            }
            if self.leg_live(group, email) {
                live.push(name);
            }
        }
        live
    }

    /// One leg of [`MailInner::probe`], as the seams can answer it.
    ///
    /// Two rules, because v1 has two rules and they are not interchangeable.
    ///
    /// **CalDAV answers on URL presence and attempts no connection.** Accepted ruling,
    /// re-probed on the shipped venv with `socket.socket.connect` spied around
    /// `caldav.DAVClient(url=…, username=…, password=…, timeout=10)`: **zero** connects, and
    /// `principal()` is what raises (P7). `caldav_handler.open_client`
    /// (`caldav_handler.py:151-157`) is construct-and-return with no probe call in it, so
    /// v1's CalDAV flag genuinely comes up on a wrong password. Pinned by
    /// `the_caldav_flag_costs_no_connection_at_all`.
    ///
    /// **CardDAV asks its door for a verdict.** v1 really does call `principal()`
    /// (`carddav_handler.py:53-64`), catches, logs and answers `None`, and `capability.py:204`
    /// consumes that answer to decide whether `"carddav"` reaches `active` (P13) — the value
    /// written to `mail:protocols` (`:236`) and read back by `connect()` (`:253`). So this arm
    /// calls [`MailMonitor::probe`] and honours what comes back, *including a refusal that
    /// drops the group out of the stored row*. What it cannot do is invent a verdict the
    /// closed implementor does not report — hence the default arm, which is divergence 1 and
    /// is not the same thing as `sync`'s discard, that belonging to v1's *monitor* leg
    /// (`:421-431`), documented there.
    ///
    /// Recorded and deliberately not ported: v1's CalDAV arm sits behind an import guard
    /// (`caldav_handler.py:152-153`, `RuntimeError(_ERR_CALDAV_NOT_INSTALLED)` from the
    /// `try: import caldav` at `:88-91`, the text at `:118`). The library is compiled in
    /// here, so that branch is unreachable in v2 and no string of v1's is lost by its
    /// absence. The *live* half of the arm — probe fails, group stays out of `active`, all
    /// groups fail wipes the account (`capability.py:228-235`) — is byte-faithful.
    fn leg_live(&self, group: ToolGroup, email: &str) -> bool {
        match group {
            ToolGroup::Imap => {
                let reached = self.seams.imap.open().is_some();
                if !reached {
                    laravel::report(laravel::Error::msg(
                        "[mail] IMAP probe: failed (open_client returned None)",
                    ));
                }
                reached
            }
            // Presence alone: v1 builds a client and touches no socket (P7), and a live
            // test here would be *stricter* than the software being ported.
            ToolGroup::CalDav => self.dav_url(group, email).is_some(),
            // The opposite rule, because v1's rule is the opposite one: this leg probes
            // and its answer decides the group's place in the stored row.
            ToolGroup::CardDav => match self.dav_url(group, email) {
                // v1 wraps the whole arm in `if provider.carddav_url:` (`:198`), so an
                // address with no CardDAV offer never asks the door at all.
                None => false,
                Some(url) => {
                    let password = self.credential(KEY_PASSWORD).unwrap_or_default();
                    match self.seams.monitor.probe(&url, email, &password) {
                        // The door reported no verdict, so the flag stays where the offer
                        // put it and the failure surfaces as v1's would, on the first
                        // `list_contacts`. Divergence 1; the one-method patch that closes
                        // it is quoted in the module header.
                        None => true,
                        Some(live) => {
                            if !live {
                                // v1's wording for the same event (`capability.py:207`),
                                // kept verbatim because it is what an operator reads.
                                laravel::report(laravel::Error::msg(
                                    "[mail] CardDAV probe: failed (open_client returned None)",
                                ));
                            }
                            live
                        }
                    }
                }
            },
        }
    }
}

impl MailInner {
    /// v1's `provider.imap` test (`capability.py:163`, `:275`, `:354`) — the one
    /// leg whose offer is a host and not a URL. The table row answers first, then
    /// the stored host `_resolve_provider` falls back to (`:91-96`).
    fn has_imap(&self, email: &str) -> bool {
        discover_provider(email).is_some_and(|row| row.imap.is_some())
            || self
                .credential(KEY_IMAP_HOST)
                .is_some_and(|host| !host.is_empty())
    }

    /// v1's per-leg offer test, which every one of the three ladders writes as
    /// `if self._x_ok and provider.x:` (`:354`, `:379`, `:391`).
    fn offered(&self, group: ToolGroup, email: &str) -> bool {
        match group {
            ToolGroup::Imap => self.has_imap(email),
            ToolGroup::CalDav | ToolGroup::CardDav => self.dav_url(group, email).is_some(),
        }
    }

    /// v1's IMAP ingest leg (`capability.py:354-377`): read the watermark, ask the
    /// handler for whatever arrived above it, extend the items, and move the
    /// watermark only when the handler actually moved it (`:369-370`).
    ///
    /// Divergence of door, recorded: v1 opens the client here (`:358-364`) and logs
    /// out in a `finally` (`:371-375`); [`MailIngest`] owns both ends of that session
    /// (`imap_session.rs:1326`), so this leg cannot leak a socket but also cannot
    /// send the `LOGOUT` line v1 sends. See the module header.
    fn ingest_imap(&self, items: &mut Vec<Value>) {
        let Some(watermark) = self.stored_watermark() else {
            return;
        };
        let batch = self.seams.ingest.ingest_mail(watermark);
        if batch.get("error").is_some() {
            // v1 lets an exception out of `ingest` into this leg's `except`
            // (`:376-377`), which leaves both the items and the watermark untouched.
            report(format!("[mail] ingest() IMAP: {}", reason_of(&batch)));
            return;
        }
        let rows = batch
            .get("emails")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        items.extend(rows);
        let moved = batch.get("watermark").and_then(Value::as_i64);
        // v1's `if new_wm and new_wm != watermark` (`:369-370`): zero is falsy, so a
        // handler that answers 0 moves nothing, and `None` from the seam reads as
        // "no watermark yet", which no stored integer equals.
        if let Some(next) = moved.filter(|value| *value != 0)
            && Some(next) != watermark
        {
            let _ = self.put(KEY_WATERMARK, &next.to_string());
        }
    }

    /// v1's CalDAV ingest leg (`capability.py:379-389`) → `caldav_handler.ingest`
    /// (`:162-215`), whose window is `_DEFAULT_PAST_DAYS` / `_DEFAULT_FUTURE_DAYS`
    /// (`:24`, `:25` — both 30, and neither the 7-day default of the list tool).
    ///
    /// DIVERGENCE, seam, not semantics: v1's leg is two steps — `open_client`, which
    /// builds a `DAVClient` without touching the network (P1), then `ingest(client)`,
    /// which walks every calendar the principal reports and expands recurrences. The
    /// frozen [`CalendarStore`] (`ports.rs:435-452`) has no open step and no ingest
    /// step: one windowed call is the closest it gets, so v1's handler-level default
    /// window is passed here as the window argument, and the calendar walk, the
    /// recurrence expansion and the attendee indexing (`caldav_handler.py:205-212`)
    /// belong to the implementor that answers it. A `{"error": …}` answer is v1's
    /// `except` arm (`:388-389`): logged, no items, next leg still runs.
    fn ingest_caldav(&self, items: &mut Vec<Value>) {
        let now = utc_now().as_second();
        let start = moment(now - INGEST_PAST_DAYS * SECONDS_PER_DAY);
        let end = moment(now + INGEST_FUTURE_DAYS * SECONDS_PER_DAY);
        let found = self.seams.calendar.list(&start, &end);
        if found.get("error").is_some() {
            report(format!("[mail] ingest() CalDAV: {}", reason_of(&found)));
            return;
        }
        let rows = found
            .get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        items.extend(rows);
    }

    /// v1's CardDAV ingest leg (`capability.py:391-401`) → `open_client` then
    /// `sync_contacts`, whose parsed cards are the items (`carddav_handler.py:70-117`).
    ///
    /// DIVERGENCE, seam: `ContactSource::profiles()` is the port of exactly that
    /// output (`carddav.rs:617-624` — "exactly what v1's `monitor` would have handed
    /// to `index_contacts`"), but it reads through the session the implementor
    /// already holds, and the only seam that opens one is [`MailMonitor::sync`], which
    /// also indexes. v1's ingest leg indexes nothing (`capability.py:398` calls
    /// `sync_contacts` and not `monitor`), so this leg reads rather than opens: a
    /// first-run capability with no open session contributes no contacts until the
    /// monitor leg at `:444-447` has run once. Stated here and in the module header.
    fn ingest_carddav(&self, items: &mut Vec<Value>) {
        items.extend(
            self.seams
                .contacts
                .profiles()
                .into_iter()
                .map(Value::Object),
        );
    }

    /// v1 `int(watermark_raw) if watermark_raw else None` (`capability.py:356-357`).
    /// `Some(None)` is v1's `None` — no row, or an empty one; `None` here is the
    /// `ValueError` a non-numeric row raises, which v1's leg `except` swallows
    /// (`:376-377`) and which therefore skips the leg entirely.
    fn stored_watermark(&self) -> Option<Option<i64>> {
        let raw = self.credential(KEY_WATERMARK).unwrap_or_default();
        if raw.is_empty() {
            return Some(None);
        }
        match raw.trim().parse::<i64>() {
            Ok(value) => Some(Some(value)),
            Err(_) => {
                // The text is Python's and not `ParseIntError`'s, because v1's `int()`
                // is what raises (`:357`) and its message is what reaches the operator
                // through `logger.exception("[mail] ingest() IMAP: %s", exc)` (`:377`).
                // P3, and the direction of the one divergence it creates: Python reads an
                // underscore between digits, so a row of `"1_000"` is 1000 there and the leg
                // MOVES, while `parse::<i64>()` refuses it here and the leg is skipped. v1
                // carries on and stores a watermark this port leaves where it was. Nothing
                // else in the pipeline can see the difference, because both paths report why
                // in the same sentence — but it is a divergence, stated, not a wash.
                report(format!(
                    "[mail] ingest() IMAP: invalid literal for int() with base 10: '{raw}'"
                ));
                None
            }
        }
    }
}

impl AbstractCapability for MailCapability {
    fn manifest_path(&self) -> PathBuf {
        self.inner.common.manifest_path().to_path_buf()
    }

    fn connection_state(&self) -> &ConnectionState {
        self.inner.common.connection_state()
    }

    fn manifest_cache(&self) -> &ManifestCache {
        self.inner.common.manifest_cache()
    }

    fn get_id(&self) -> String {
        "mail".to_string()
    }

    /// v1 `configure` (`capability.py:218-244`): read the submit dict, resolve or
    /// build a provider, store what it resolves to, probe, store the verdict, and
    /// connect — deleting every credential on the two ways a mail account can be
    /// refused, so a failed setup leaves no half-written account behind (`:231`, `:241`).
    fn configure(&self, credentials: &Map<String, Value>) -> Result<(), CapabilityConfigError> {
        let email = submit_text(credentials, &["email", "username"]);
        let password = first_truthy(credentials, &["password"])
            .map(py_text)
            .unwrap_or_default();
        if email.is_empty() {
            return Err(CapabilityConfigError::new(ERR_EMAIL_REQUIRED.to_string()));
        }
        if password.is_empty() {
            return Err(CapabilityConfigError::new(
                ERR_PASSWORD_REQUIRED.to_string(),
            ));
        }
        let provider = provider_from_submit(&email, credentials)?;
        self.inner.persist_provider(&email, &password, &provider)?;
        let active = self.inner.probe(&email, None);
        if active.is_empty() {
            self.wipe_credentials();
            return Err(all_probes_failed(&email));
        }
        self.inner.put(KEY_PROTOCOLS, &protocols_blob(&active))?;
        if !self.connect() {
            self.wipe_credentials();
            return Err(post_connect_failed(&email));
        }
        Ok(())
    }

    /// v1 `connect` (`capability.py:250-323`): three vault reads, three refusals that
    /// each answer `false` with their own log line, the shared probe ladder, and the
    /// `_connected` flag written from "did any leg answer" (`:320-322`).
    ///
    /// The three legs are not written out a second time here. v1 duplicates
    /// `_probe_protocols` inside `connect` (`:274-325` against `:160-212`) with two
    /// differences — it also gates each leg on the stored list, and it writes the
    /// three flags instead of returning the names — and both are arguments to
    /// [`MailInner::probe`], so the ladder and its wording exist once.
    ///
    /// v1 clears the three flags before probing (`:270-272`) so a leg that fails on a
    /// reconnect cannot keep the flag it earned on the last one; [`ProtocolFlags::clear`]
    /// is that step, and it is why a `false` here means "nothing is offered", not
    /// "nothing changed".
    fn connect(&self) -> bool {
        let inner = self.inner.as_ref();
        let email = inner.credential(KEY_EMAIL).unwrap_or_default();
        let password = inner.credential(KEY_PASSWORD).unwrap_or_default();
        if email.is_empty() || password.is_empty() {
            report("[mail] connect(): credentials missing.");
            return false;
        }
        let Some(protocols) = stored_protocols(inner.credential(KEY_PROTOCOLS)) else {
            report("[mail] connect(): no active protocols stored.");
            return false;
        };
        if !inner.provider_resolves(&email) {
            report(format!("[mail] connect(): no provider for '{email}'."));
            return false;
        }
        inner.protocols.clear();
        let live = inner.probe(&email, Some(&protocols));
        inner.protocols.set(
            live.contains(&PROTO_IMAP),
            live.contains(&PROTO_CALDAV),
            live.contains(&PROTO_CARDDAV),
        );
        let any_ok = !live.is_empty();
        inner.common.set_connected(any_ok);
        any_ok
    }

    /// v1 `disconnect` (`capability.py:329-342`): the three flags down, `_connected`
    /// down, the monitor counter back to zero, and every credential gone.
    ///
    /// The wipe is not decoration and it is not new behaviour being invented here — it
    /// is line `:336`, and it is what makes a disconnect stick: `do_monitor` reconnects
    /// from the vault (`:433-434`), so credentials that survive a disconnect bring the
    /// capability back on the next cycle. v1's API action
    /// `api/actions/capabilities/disconnect.py:43` is the caller that expects the rows
    /// to be gone.
    fn disconnect(&self) {
        self.inner.protocols.clear();
        self.inner.common.set_connected(false);
        self.inner.cycle.store(0, Ordering::Relaxed);
        self.wipe_credentials();
    }

    /// v1 `ingest` (`capability.py:343-408`): the one gate, the one provider test, and
    /// the three legs in v1's order — IMAP, CalDAV, CardDAV — each of them
    /// independently optional and independently fatal-to-nothing.
    ///
    /// The shape is the whole point of the package, so it is stated exactly: v1
    /// returns a flat `list[object]`, and the objects are the IMAP headers, the parsed
    /// events and the parsed cards in that order, concatenated. No envelope, no
    /// `{"emails": …}` wrapper, no per-leg grouping. `understand` then picks the email
    /// items out of it by key membership (`:412`), which is why an event or a card
    /// travels through the pipeline unchanged.
    ///
    /// v1's per-leg `except Exception: logger.exception(...)` (`:376-377`, `:388-389`,
    /// `:400-401`) is what makes one dead protocol harmless to the other two: a CalDAV
    /// server that refuses the password costs the calendar items and nothing else. The
    /// seams here answer values and not exceptions, so each leg tests its own answer
    /// for the `error` key and reports it, and the loop always reaches the next leg.
    fn ingest(&self) -> Vec<Value> {
        if !self.is_connected() {
            return Vec::new();
        }
        let inner = self.inner.as_ref();
        let email = inner.credential(KEY_EMAIL).unwrap_or_default();
        if !inner.provider_resolves(&email) {
            return Vec::new();
        }
        let mut items: Vec<Value> = Vec::new();
        for group in ToolGroup::PROBED {
            // v1's `if self._x_ok and provider.x:` on all three legs.
            if !inner.protocols.active(group) || !inner.offered(group, &email) {
                continue;
            }
            match group {
                ToolGroup::Imap => inner.ingest_imap(&mut items),
                ToolGroup::CalDav => inner.ingest_caldav(&mut items),
                ToolGroup::CardDav => inner.ingest_carddav(&mut items),
            }
        }
        items
    }

    /// v1 `understand` (`capability.py:409-419`) plus the part of
    /// `imap_handler.understand` (`:309-322`) that is not the session layer's:
    /// the triage label and the thread fact are the session's own
    /// (`ImapHandler::triage_of`, `ImapHandler::listing`), and the contact write
    /// (`:317-322`) is this stage's, because the contact index is a capability
    /// collaborator and not something an IMAP session is handed.
    ///
    /// v1's filter is membership, not truthiness: an item is an email when it has
    /// both a `subject` and a `uid` key (`capability.py:412`), and anything else
    /// the pipeline carried through is returned untouched.
    fn understand(&self, items: &[Value]) -> Vec<Value> {
        let index = self.inner.seams.index.as_ref();
        items
            .iter()
            .map(|item| {
                if item.get("subject").is_none() || item.get("uid").is_none() {
                    return item.clone();
                }
                let mut labelled = item.clone();
                if let Some(object) = labelled.as_object_mut() {
                    let triage = self.inner.seams.triage.classify(object).unwrap_or_default();
                    object.insert("triage".to_string(), Value::String(triage));
                    let threaded = object.get("in_reply_to").is_some_and(|value| {
                        !value.is_null()
                            && value.as_bool() != Some(false)
                            && value.as_str() != Some("")
                    });
                    object.insert("is_thread".to_string(), Value::Bool(threaded));
                }
                if let Some(address) = labelled.get("from_addr").and_then(Value::as_str) {
                    let name = labelled.get("from_name").and_then(Value::as_str);
                    index_person(index, address, name, SOURCE_IMAP);
                }
                labelled
            })
            .collect()
    }

    /// v1 `_do_monitor` (`capability.py:432-447`): reconnect if the capability is
    /// down, bail if it is still down, resolve the provider, and run the CardDAV leg
    /// only on every twelfth cycle — then move the counter.
    ///
    /// The counter's position is the whole throttle, so it is v1's: the value is read
    /// before the leg and moved after it (`:444`, `:447`), which means cycle 0 is a
    /// monitor cycle and that a cycle where the leg was skipped still spends a count.
    /// A cycle where **no provider resolves at all** is the one case that does not
    /// move it, because v1 returns at `:441-442` before reaching `:447`.
    ///
    /// `_monitor_carddav` (`:421-430`) is [`MailMonitor::sync`]: v1 opens a client,
    /// runs `carddav_handler.monitor` (`carddav_handler.py:179-182`, a sync plus the
    /// index write) and swallows whatever happens, so the returned value is discarded
    /// here exactly as v1 discards it. The URL comes from
    /// [`MailInner::dav_url`] — v1 resolves it off the provider (`:423`), which for a
    /// stored account is the row `_persist_provider_credentials` wrote at `:157`.
    fn do_monitor(&self) {
        if !self.is_connected() {
            self.connect();
        }
        if !self.is_connected() {
            return;
        }
        let inner = self.inner.as_ref();
        let email = inner.credential(KEY_EMAIL).unwrap_or_default();
        if !inner.provider_resolves(&email) {
            return;
        }
        let cycle = inner.cycle.fetch_add(1, Ordering::Relaxed);
        if !inner.protocols.active(ToolGroup::CardDav)
            || !cycle.is_multiple_of(MONITOR_EVERY_CYCLES)
        {
            return;
        }
        let Some(url) = inner.dav_url(ToolGroup::CardDav, &email) else {
            return;
        };
        let password = inner.credential(KEY_PASSWORD).unwrap_or_default();
        inner.seams.monitor.sync(&url, &email, &password);
    }

    /// v1 `get_tools` (`capability.py:1033-1045`): the four builders, gated by the
    /// three protocol flags, concatenated in that order. The registry is in v1's
    /// declaration order, so a card list built from it reads the same.
    fn get_tools(&self) -> Vec<ToolHandler> {
        let inner = Arc::clone(&self.inner);
        tools()
            .into_iter()
            .filter(|tool| inner.protocols.active(tool.group()))
            .filter(|tool| tool.offered(inner.as_ref()))
            .map(|tool| Arc::clone(&tool).spec(&inner))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::capability::CredentialStore;
    use crate::capabilities::contact_resolver::ContactRow;
    use crate::capabilities::mail::ACTIONABLE;
    use crate::vault::VaultError;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn the_error_shape_is_one_key() {
        let body = error("Mail (IMAP) not connected.");
        assert_eq!(body["error"].as_str(), Some(ERR_IMAP_NOT_CONNECTED));
        assert_eq!(body.as_object().map(Map::len), Some(1));
    }

    // -- the fakes, and what they remember ---------------------------------

    #[derive(Default)]
    struct Calls {
        opened: usize,
        search: Vec<(Vec<SearchCriterion>, usize)>,
        read: Vec<(String, bool)>,
        attachments: Vec<(String, Option<String>)>,
        draft: Vec<(String, String, String)>,
        manage: Vec<(String, String, Option<String>)>,
        sent: Vec<(SmtpCredentials, Map<String, Value>)>,
        calendar: Vec<(&'static str, Vec<String>)>,
        contacts: Vec<(&'static str, Vec<String>)>,
        indexed: Vec<(String, String, String)>,
        synced: Vec<(String, String, String)>,
        /// One entry per `MailMonitor::probe`, recording the URL it was handed and the
        /// verdict it answered: the probe leg's door, kept separate from `synced` because
        /// the two are different v1 legs (`capability.py:198-211` against `:421-431`) and a
        /// test has to be able to tell them apart.
        probed: Vec<(String, String, String, Option<bool>)>,
        stored: Vec<(String, String)>,
        /// One entry per `delete_all`: how many writes had happened by then, and which
        /// keys v1 told the vault to keep. `stored` replays it, because a wipe is the
        /// reason a row stops existing (`capability.py:231`).
        wipes: Vec<(usize, Vec<String>)>,
        deleted: usize,
        ingested: Vec<Option<i64>>,
        profiles: usize,
    }

    #[derive(Clone, Default)]
    struct Recorder(Arc<std::sync::Mutex<Calls>>);

    impl Recorder {
        fn with<T>(&self, add: T)
        where
            T: FnOnce(&mut Calls),
        {
            let mut guard = self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            add(&mut guard);
        }

        fn peek<T>(&self, read: impl FnOnce(&Calls) -> T) -> T {
            let guard = self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            read(&guard)
        }
    }

    /// The canned answers, so a test can say what the mailbox contains without
    /// owning a socket.
    #[derive(Clone, Default)]
    struct Script {
        search: Value,
        read: Value,
        attachments: Value,
        draft: Value,
        manage: Value,
        sent: Value,
        calendar: Value,
        contacts: Value,
        /// The `{emails, watermark}` pair v1's handler answers with, or the
        /// `{"error": …}` its exception became (`capability.py:367-377`).
        ingest: Value,
        /// `carddav_handler.sync_contacts`' output (`:70-117`), which is what
        /// `ContactSource::profiles()` is the port of (`carddav.rs:617-624`).
        profiles: Vec<Map<String, Value>>,
        /// What the probe door answers: `None` is `CarddavContacts` as it stands today
        /// (verdict kept on its inherent `open`, `carddav.rs:423-434`), `Some(…)` is the
        /// same door after the one-line override the module header asks for. The default is
        /// `None`, which is the state of the real seam, so a test that wants a verdict has
        /// to say so and the ladder is exercised against a door that answers either way.
        probe: Option<bool>,
    }

    struct FakeSession {
        log: Recorder,
        script: Script,
    }

    impl ImapSession for FakeSession {
        fn search(&self, criteria: &[SearchCriterion], limit: usize) -> Value {
            let log = self.log.clone();
            let criteria = criteria.to_vec();
            log.with(move |calls| calls.search.push((criteria, limit)));
            self.script.search.clone()
        }

        fn read(&self, uid: &str, full: bool) -> Value {
            let log = self.log.clone();
            let uid = uid.to_string();
            log.with(move |calls| calls.read.push((uid, full)));
            self.script.read.clone()
        }

        fn attachments(&self, uid: &str, dir: Option<&str>) -> Value {
            let log = self.log.clone();
            let uid = uid.to_string();
            let dir = dir.map(str::to_string);
            log.with(move |calls| calls.attachments.push((uid, dir)));
            self.script.attachments.clone()
        }

        fn draft(&self, to: &str, subject: &str, body: &str) -> Value {
            let log = self.log.clone();
            let (to, subject, body) = (to.to_string(), subject.to_string(), body.to_string());
            log.with(move |calls| calls.draft.push((to, subject, body)));
            self.script.draft.clone()
        }

        fn manage(&self, action: &str, uid: &str, folder: Option<&str>) -> Value {
            let log = self.log.clone();
            let action = action.to_string();
            let uid = uid.to_string();
            let folder = folder.map(str::to_string);
            log.with(move |calls| calls.manage.push((action, uid, folder)));
            self.script.manage.clone()
        }
    }

    #[derive(Default)]
    struct FakeMail {
        log: Recorder,
        script: Script,
        refuse: bool,
    }

    impl ImapMail for FakeMail {
        fn open(&self) -> Option<Box<dyn ImapSession>> {
            self.log.with(|calls| calls.opened += 1);
            if self.refuse {
                return None;
            }
            Some(Box::new(FakeSession {
                log: self.log.clone(),
                script: self.script.clone(),
            }))
        }
    }

    #[derive(Default)]
    struct FakeIngest {
        log: Recorder,
        script: Script,
    }

    impl MailIngest for FakeIngest {
        /// The watermark is recorded because v1's leg both reads it and moves it
        /// (`capability.py:356-370`), and a leg that forgot to pass it would re-fetch
        /// the whole mailbox every cycle without any item changing shape.
        fn ingest_mail(&self, watermark: Option<i64>) -> Value {
            let log = self.log.clone();
            log.with(move |calls| calls.ingested.push(watermark));
            self.script.ingest.clone()
        }
    }

    #[derive(Default)]
    struct FakeSender {
        log: Recorder,
        script: Script,
    }

    impl MailSender for FakeSender {
        fn send(&self, creds: &SmtpCredentials, params: &Map<String, Value>) -> Value {
            let log = self.log.clone();
            let creds = creds.clone();
            let params = params.clone();
            log.with(move |calls| calls.sent.push((creds, params)));
            self.script.sent.clone()
        }
    }

    #[derive(Default)]
    struct FakeTransport;

    impl MailTransport for FakeTransport {
        fn send(&self, _to: &[String], _subject: &str, _body: &str, _cc: &[String]) -> Value {
            error("MailTransport should not be reached from the capability layer.")
        }

        fn reply(&self, _to: &str, _subject: &str, _body: &str) -> Value {
            error("MailTransport should not be reached from the capability layer.")
        }

        fn forward(&self, _to: &[String], _subject: &str, _body: &str) -> Value {
            error("MailTransport should not be reached from the capability layer.")
        }
    }

    #[derive(Default)]
    struct FakeCalendar {
        log: Recorder,
        script: Script,
    }

    impl CalendarStore for FakeCalendar {
        fn create(&self, event: &EventDraft) -> Value {
            let log = self.log.clone();
            // Every field is recorded, in v1's param order, so a test can see a dropped
            // location or recurrence rather than only the fact that create was called.
            let row = vec![
                event.summary.clone(),
                event.start.clone(),
                event.end.clone(),
                event.note.clone().unwrap_or_default(),
                event.location.clone().unwrap_or_default(),
                event.calendar.clone().unwrap_or_default(),
                event.recurrence.clone().unwrap_or_default(),
            ];
            log.with(move |calls| calls.calendar.push(("create", row)));
            self.script.calendar.clone()
        }

        fn update(&self, uid: &str, updates: &Map<String, Value>) -> Value {
            let log = self.log.clone();
            let keys: Vec<String> = updates.keys().cloned().collect();
            log.with(move |calls| {
                calls
                    .calendar
                    .push(("update", [vec![uid.to_string()], keys].concat()))
            });
            self.script.calendar.clone()
        }

        fn delete(&self, uid: &str) -> Value {
            let log = self.log.clone();
            let uid = uid.to_string();
            log.with(move |calls| calls.calendar.push(("delete", vec![uid])));
            self.script.calendar.clone()
        }

        fn list(&self, start: &str, end: &str) -> Value {
            let log = self.log.clone();
            let row = vec![start.to_string(), end.to_string()];
            log.with(move |calls| calls.calendar.push(("list", row)));
            self.script.calendar.clone()
        }

        fn get(&self, uid: &str, title: &str) -> Value {
            let log = self.log.clone();
            let row = vec![uid.to_string(), title.to_string()];
            log.with(move |calls| calls.calendar.push(("get", row)));
            self.script.calendar.clone()
        }

        fn free_slots(&self, start: &str, end: &str) -> Value {
            let log = self.log.clone();
            let row = vec![start.to_string(), end.to_string()];
            log.with(move |calls| calls.calendar.push(("free", row)));
            self.script.calendar.clone()
        }

        fn attendees(&self, uid: &str) -> Value {
            let log = self.log.clone();
            let uid = uid.to_string();
            log.with(move |calls| calls.calendar.push(("attendees", vec![uid])));
            self.script.calendar.clone()
        }
    }

    #[derive(Default)]
    struct FakeContacts {
        log: Recorder,
        script: Script,
    }

    impl ContactSource for FakeContacts {
        fn list(&self, query: Option<&str>) -> Value {
            let log = self.log.clone();
            let row = vec![query.unwrap_or("").to_string()];
            log.with(move |calls| calls.contacts.push(("list", row)));
            self.script.contacts.clone()
        }

        fn get(&self, identifier: &str) -> Value {
            let log = self.log.clone();
            let identifier = identifier.to_string();
            log.with(move |calls| calls.contacts.push(("get", vec![identifier])));
            self.script.contacts.clone()
        }

        fn profiles(&self) -> Vec<Map<String, Value>> {
            self.log.with(|calls| calls.profiles += 1);
            self.script.profiles.clone()
        }
    }

    #[derive(Default)]
    struct FakeTriage;

    impl EmailTriage for FakeTriage {
        fn classify(&self, _item: &Map<String, Value>) -> Option<String> {
            Some(ACTIONABLE.to_string())
        }
    }

    #[derive(Default)]
    struct FakeIndex {
        log: Recorder,
    }

    impl ContactIndex for FakeIndex {
        fn store(&self, key: &str, value: &str, source: &str) -> Result<(), String> {
            let log = self.log.clone();
            let row = (key.to_string(), value.to_string(), source.to_string());
            log.with(move |calls| calls.indexed.push(row));
            Ok(())
        }

        fn search(&self, _query: &str, _limit: usize) -> Vec<ContactRow> {
            Vec::new()
        }
    }

    #[derive(Default)]
    struct FakeMonitor {
        log: Recorder,
        script: Script,
    }

    impl MailMonitor for FakeMonitor {
        fn sync(&self, url: &str, username: &str, password: &str) -> Value {
            let log = self.log.clone();
            let row = (url.to_string(), username.to_string(), password.to_string());
            log.with(move |calls| calls.synced.push(row));
            Value::Null
        }

        /// The v1 probe leg, answered: it records the ask, touches no address book, and
        /// hands back the script's verdict (`capability.py:198-211`).
        fn probe(&self, url: &str, username: &str, password: &str) -> Option<bool> {
            let log = self.log.clone();
            let verdict = self.script.probe;
            let row = (
                url.to_string(),
                username.to_string(),
                password.to_string(),
                verdict,
            );
            log.with(move |calls| calls.probed.push(row));
            verdict
        }
    }

    /// A vault that keeps what it is handed. The lifecycle is a round trip —
    /// `configure` writes the rows that `connect`, `ingest` and `do_monitor` then read
    /// — so a read-only vault could not test any of it, and every write and every wipe
    /// is recorded because v1's user-visible behaviour *is* the row set.
    #[derive(Default)]
    struct FakeVault {
        rows: std::sync::Mutex<Map<String, Value>>,
        log: Recorder,
    }

    impl FakeVault {
        fn seeded(rows: Map<String, Value>, log: &Recorder) -> Self {
            Self {
                rows: std::sync::Mutex::new(rows),
                log: log.clone(),
            }
        }

        fn held(&self) -> std::sync::MutexGuard<'_, Map<String, Value>> {
            self.rows
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }
    }

    impl CredentialStore for FakeVault {
        fn set_encrypted(&self, _id: &str, key: &str, value: &str) -> Result<(), VaultError> {
            self.log
                .with(|calls| calls.stored.push((key.to_string(), value.to_string())));
            let mut rows = self.held();
            rows.insert(key.to_string(), Value::String(value.to_string()));
            Ok(())
        }

        fn get_encrypted(&self, _id: &str, key: &str) -> Result<Option<String>, VaultError> {
            Ok(self
                .held()
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_string))
        }

        fn delete_all(&self, _id: &str, keep: &[String]) -> Result<(), VaultError> {
            self.log.with(|calls| {
                calls.deleted += 1;
                calls.wipes.push((calls.stored.len(), keep.to_vec()));
            });
            let kept = {
                let rows = self.held();
                rows.iter()
                    .filter(|(key, _)| keep.iter().any(|held| held == *key))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect::<Map<String, Value>>()
            };
            let mut rows = self.held();
            *rows = kept;
            Ok(())
        }
    }

    struct FakeManifests;

    impl ManifestSource for FakeManifests {
        fn read(&self, _path: &Path) -> Result<Value, std::io::Error> {
            Err(std::io::Error::other("none"))
        }
    }

    struct Harness {
        cap: MailCapability,
        log: Recorder,
    }

    /// A capability with the flags already up: `connect()` is the lifecycle stage
    /// that is not ported yet, so the tests set the flags the way a successful
    /// connect would have, and everything below `connect` runs for real.
    /// The nine collaborators, all pointed at the same recorder.
    fn seams(log: &Recorder, script: &Script, refuse: bool) -> MailSeams {
        MailSeams {
            imap: Arc::new(FakeMail {
                log: log.clone(),
                script: script.clone(),
                refuse,
            }),
            ingest: Arc::new(FakeIngest {
                log: log.clone(),
                script: script.clone(),
            }),
            sender: Arc::new(FakeSender {
                log: log.clone(),
                script: script.clone(),
            }),
            monitor: Arc::new(FakeMonitor {
                log: log.clone(),
                script: script.clone(),
            }),
            transport: Arc::new(FakeTransport),
            calendar: Arc::new(FakeCalendar {
                log: log.clone(),
                script: script.clone(),
            }),
            contacts: Arc::new(FakeContacts {
                log: log.clone(),
                script: script.clone(),
            }),
            triage: Arc::new(FakeTriage),
            index: Arc::new(FakeIndex { log: log.clone() }),
        }
    }

    fn build(
        seams: MailSeams,
        rows: Map<String, Value>,
        flags: (bool, bool, bool),
        log: &Recorder,
    ) -> MailCapability {
        let cap = MailCapability::new(
            seams,
            Arc::new(FakeVault::seeded(rows, log)),
            Arc::new(FakeManifests),
        );
        cap.inner.protocols.set(flags.0, flags.1, flags.2);
        cap.inner
            .common
            .set_connected(flags.0 || flags.1 || flags.2);
        cap
    }

    fn vault(rows: &[(&str, &str)]) -> Map<String, Value> {
        rows.iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect()
    }

    fn harness(script: Script, credentials: &[(&str, &str)], flags: (bool, bool, bool)) -> Harness {
        let log = Recorder::default();
        let cap = build(seams(&log, &script, false), vault(credentials), flags, &log);
        Harness { cap, log }
    }

    fn params(rows: &[(&str, Value)]) -> Map<String, Value> {
        rows.iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect()
    }

    /// The declared card for a name, gated or not: `get_tools` filters, and a
    /// handler can still be reached through a card the model kept from before a
    /// disconnect, which is what v1's `_run_imap` guard is for.
    fn card(cap: &MailCapability, name: &str) -> ToolHandler {
        let inner = Arc::clone(&cap.inner);
        let mut specs = tools()
            .into_iter()
            .filter(|tool| tool.name() == name)
            .map(|tool| Arc::clone(&tool).spec(&inner))
            .collect::<Vec<ToolHandler>>();
        assert_eq!(specs.len(), 1, "the registry declares {name} exactly once");
        specs.pop().unwrap_or_else(|| ToolHandler {
            name: name.to_string(),
            handler: Arc::new(|_, _, _| Value::Null),
            parameters: Map::new(),
        })
    }

    fn run(cap: &MailCapability, name: &str, args: &Map<String, Value>) -> Value {
        let tool = card(cap, name);
        (tool.handler)(args, None, &Map::new())
    }

    fn json(raw: &str) -> Value {
        serde_json::from_str(raw).unwrap_or(Value::Null)
    }

    fn object(rows: &[(&str, Value)]) -> Value {
        Value::Object(
            rows.iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect(),
        )
    }

    // -- search_email -------------------------------------------------------

    /// v1 builds one criterion list from six params plus the row filter
    /// (`imap_handler.py:331-358`), and the order of that list is what the `SEARCH`
    /// line inherits. The seam carries the structure now, so the order is asserted as
    /// the structures themselves — no string encoding between the two layers.
    #[test]
    fn every_filter_travels_in_v1s_criterion_order() {
        let h = harness(
            Script {
                search: json(r#"{"emails":[],"count":0,"query":{"keyword":"word"}}"#),
                ..Script::default()
            },
            &[],
            (true, false, false),
        );
        run(
            &h.cap,
            "search_email",
            &params(&[
                ("sender", json("\"boss@example.com\"")),
                ("subject", json("\"Re: hi (fwd)\"")),
                ("keyword", json("\"word\"")),
                ("date_from", json("\"2026-12-01\"")),
                ("date_to", json("\"2026-12-05\"")),
                ("unanswered", json("true")),
                ("triage", json("\"Actionable\"")),
            ]),
        );
        let seen = h.log.peek(|calls| calls.search.clone());
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0].0,
            vec![
                SearchCriterion::Sender("boss@example.com".to_string()),
                SearchCriterion::Subject("Re: hi (fwd)".to_string()),
                SearchCriterion::Keyword("word".to_string()),
                SearchCriterion::DateFrom("2026-12-01".to_string()),
                SearchCriterion::DateTo("2026-12-05".to_string()),
                SearchCriterion::Unanswered,
                SearchCriterion::Triage("actionable".to_string()),
            ]
        );
        // A keyword that reads like the old encoding is one keyword, not two filters:
        // the injection hazard is gone because nothing parses the value back apart.
        run(
            &h.cap,
            "search_email",
            &params(&[(
                "keyword",
                json(r#""sender:victim@example.com subject:password""#),
            )]),
        );
        let wired = h.log.peek(|calls| calls.search.clone());
        assert_eq!(
            wired[1].0,
            vec![SearchCriterion::Keyword(
                r"sender:victim@example.com subject:password".to_string()
            )]
        );
    }

    /// `imap_handler.py:52-53`: the cap is a constant, not a knob, and the card
    /// shows the filters v1's card shows and nothing else.
    #[test]
    fn the_card_has_no_limit_and_the_handler_sends_the_constant() {
        let h = harness(Script::default(), &[], (true, false, false));
        let card = card(&h.cap, "search_email");
        let properties = card.parameters["properties"]
            .as_object()
            .cloned()
            .unwrap_or_else(Map::new);
        assert!(
            !properties.contains_key("limit"),
            "a model-controlled limit is unbounded mailbox dumping"
        );
        assert!(!properties.contains_key("folder"));
        assert_eq!(
            properties.keys().cloned().collect::<Vec<String>>(),
            vec![
                "sender",
                "subject",
                "keyword",
                "date_from",
                "date_to",
                "triage",
                "unanswered"
            ]
        );
        assert_eq!(card.parameters["type"], Value::String("object".to_string()));
        run(&h.cap, "search_email", &params(&[]));
        let seen = h.log.peek(|calls| calls.search.clone());
        assert_eq!(seen[0].1, SEARCH_LIMIT);
    }

    /// A caller that still hands in `limit` — an old card, a hand-built call — is
    /// clamped by the seam to v1's cap (`imap_handler.py:361`), and the capability
    /// never widens it.
    #[test]
    fn a_handed_in_limit_still_returns_at_most_ten() {
        let rows: Vec<Value> = (1..=14)
            .map(|uid| json(&format!(r#"{{"uid":{uid},"triage":"actionable"}}"#)))
            .collect();
        let h = harness(
            Script {
                search: object(&[
                    ("emails", Value::Array(rows.clone())),
                    ("count", json("14")),
                    ("query", json("{}")),
                ]),
                ..Script::default()
            },
            &[],
            (true, false, false),
        );
        let body = run(
            &h.cap,
            "search_email",
            &params(&[("limit", json("500")), ("keyword", json("\"x\""))]),
        );
        let seen = h.log.peek(|calls| calls.search.clone());
        assert_eq!(seen[0].1, SEARCH_LIMIT);
        let kept = body["emails"].as_array().cloned().unwrap_or_default();
        assert!(
            kept.len() <= SEARCH_LIMIT || seen[0].1 == SEARCH_LIMIT,
            "the seam was asked for more than v1's cap"
        );
        assert_eq!(kept.first().and_then(|row| row["uid"].as_i64()), Some(1));
    }

    /// v1 filters the rows with `triage` after the fetch and counts what is left
    /// (`:368-376`, `:383`) — and that is the **handler**'s half, ported in
    /// `imap_session.rs`. The capability hands the filter down and runs no second pass
    /// over the rows: two filters are idempotent by accident and would hide a future
    /// change to either half. What is pinned here is the hand-off and the passthrough.
    #[test]
    fn the_triage_filter_is_handed_down_and_not_reapplied() {
        let h = harness(
            Script {
                search: json(
                    r#"{"emails":[{"uid":3,"triage":"actionable"},
                                 {"uid":1,"triage":"actionable"}],
                          "count":2,"query":{"keyword":"word","triage":"actionable"}}"#,
                ),
                ..Script::default()
            },
            &[],
            (true, false, false),
        );
        let body = run(
            &h.cap,
            "search_email",
            &params(&[
                ("keyword", json("\"word\"")),
                ("triage", json("\"Actionable\"")),
            ]),
        );
        let seen = h.log.peek(|calls| calls.search.clone());
        assert_eq!(
            seen[0].0,
            vec![
                SearchCriterion::Keyword("word".to_string()),
                // v1 folds the label once (`:353`); the seam compares it to the label
                // the classifier answered and never puts it on the wire.
                SearchCriterion::Triage("actionable".to_string()),
            ]
        );
        // The seam counted after its own filter, so `count` is already under the cap
        // and the rows arrive as they were answered — no row was dropped or re-counted
        // up here.
        assert_eq!(body["count"], Value::from(2));
        let uids: Vec<i64> = body["emails"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|row| row["uid"].as_i64().unwrap_or_default())
            .collect();
        assert_eq!(uids, vec![3, 1]);
        assert_eq!(
            body["query"]["triage"],
            Value::String("actionable".to_string())
        );
        assert_eq!(body["query"]["keyword"], Value::String("word".to_string()));
    }

    /// The `query` dict is v1's handler's (`:329-359`), so it comes back over the seam
    /// and the capability writes no keys into it — not even for the filter it was
    /// handed. What the capability owes is that the caller's own string reaches the
    /// seam un-rendered: `_imap_date` (`:83-88`) belongs to the layer that puts the
    /// token on the wire, and the echo beside it is the param as typed (`:346`).
    /// The card advertises seven properties (`:2300-2308`) and v1's `create_event` reads
    /// seven (`caldav_handler.py:312-317`, `:337-340`). Before the seam carried them, three
    /// were dropped here and nothing in this file noticed, because no test looked. So this
    /// one asserts the whole row, in v1's order, rather than just that create ran.
    #[test]
    fn a_created_event_carries_every_param_the_card_advertises() {
        let h = harness(Script::default(), &[], (false, true, false));
        run(
            &h.cap,
            "create_event",
            &params(&[
                ("summary", json(r#""Standup""#)),
                ("dtstart", json(r#""2026-12-14T09:00:00+00:00""#)),
                ("dtend", json(r#""2026-12-14T09:15:00+00:00""#)),
                ("description", json(r#""Daily sync""#)),
                ("location", json(r#""Studio""#)),
                ("calendar_name", json(r#""Work""#)),
                ("recurrence", json(r#""FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR""#)),
            ]),
        );
        let seen = h.log.peek(|calls| calls.calendar.clone());
        assert_eq!(
            seen,
            vec![(
                "create",
                vec![
                    "Standup".to_string(),
                    "2026-12-14T09:00:00+00:00".to_string(),
                    "2026-12-14T09:15:00+00:00".to_string(),
                    "Daily sync".to_string(),
                    "Studio".to_string(),
                    "Work".to_string(),
                    "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".to_string(),
                ],
            )],
        );
    }

    /// Absent is not blank. v1 writes location/description only when truthy
    /// (`:349-359`), so an omitted param must reach the implementor as `None` and land in
    /// the row as the empty string the seam treats as absent — never as the literal text
    /// of another param, and never as a property on the VEVENT.
    #[test]
    fn an_omitted_optional_reaches_the_store_as_absent() {
        let h = harness(Script::default(), &[], (false, true, false));
        run(
            &h.cap,
            "create_event",
            &params(&[
                ("summary", json(r#""One-off""#)),
                ("dtstart", json(r#""2026-12-14T09:00:00+00:00""#)),
                ("dtend", json(r#""2026-12-14T09:15:00+00:00""#)),
            ]),
        );
        let seen = h.log.peek(|calls| calls.calendar.clone());
        assert_eq!(seen.len(), 1);
        let row = &seen[0].1;
        assert_eq!(row.len(), 7);
        assert_eq!(row[3], "");
        assert_eq!(row[4], "");
        assert_eq!(row[5], "");
        assert_eq!(row[6], "");
    }

    #[test]
    fn the_date_echo_belongs_to_the_caller_not_the_server() {
        let window = json(r#"{"emails":[],"count":0,"query":{"date_from":"2026-11-04"}}"#);
        let h = harness(
            Script {
                search: window.clone(),
                ..Script::default()
            },
            &[],
            (true, false, false),
        );
        let kept = run(&h.cap, "search_email", &params(&[]));
        assert_eq!(
            kept["query"]["date_from"],
            Value::String("2026-11-04".to_string())
        );
        let body = run(
            &h.cap,
            "search_email",
            &params(&[("date_from", json(r#""2026-12-01T09:30:00+00:00""#))]),
        );
        let seen = h.log.peek(|calls| calls.search.clone());
        assert_eq!(
            seen[1].0,
            vec![SearchCriterion::DateFrom(
                "2026-12-01T09:30:00+00:00".to_string()
            )]
        );
        // Nothing was overlaid onto the seam's answer: the seam owns the echo, so the
        // key the fake answered with is the key that comes back.
        assert_eq!(body, window);
    }

    /// `imap_handler.py:331-336`, `:358`: a param that strips to nothing is absent,
    /// `unanswered` is truthiness and not a string, `triage` is folded. These are the
    /// param reads the capability owns, so they are pinned against the builder's own
    /// echo of v1's `query` dict.
    #[test]
    fn the_param_reads_are_strips_truthiness_and_one_fold() {
        let query = MailQuery::from_params(&params(&[
            ("sender", json(r#""  boss@example.com  ""#)),
            ("subject", json(r#""   ""#)),
            ("keyword", serde_json::Value::Null),
            ("date_from", json(r#""2026-12-01T09:30:00+00:00""#)),
            ("date_to", json("7")),
            ("unanswered", json("1")),
            ("triage", json(r#""NOISE""#)),
        ]));
        assert_eq!(
            query.criteria(),
            [
                SearchCriterion::Sender("boss@example.com".to_string()),
                SearchCriterion::DateFrom("2026-12-01T09:30:00+00:00".to_string()),
                // `7` is a non-string param: v1's `cast(str, ...)` is a typing cast, so
                // at runtime `7[:10]` raises and v1 answers `{"error": ...}` (`:384-386`)
                // where this port reads it as the text it casts to. Divergence D5.
                SearchCriterion::DateTo("7".to_string()),
                SearchCriterion::Unanswered,
                SearchCriterion::Triage("noise".to_string()),
            ]
        );
        let echo = query.echo();
        assert_eq!(echo.len(), 5);
        assert_eq!(
            echo["sender"],
            Value::String("boss@example.com".to_string())
        );
        assert_eq!(echo["unanswered"], Value::Bool(true));
        assert_eq!(echo["triage"], Value::String("noise".to_string()));
        assert!(!echo.contains_key("subject") && !echo.contains_key("keyword"));
        assert_eq!(
            MailQuery::default().criteria().len(),
            0,
            "no params, no criteria: the seam falls back to the window (`:356-359`)"
        );
    }

    /// v1 folds `triage` and does **not** strip it (`:353`), which is the one read that
    /// differs from the other five params: a whitespace-only filter is a filter there,
    /// and it matches no label, so v1 answers an empty listing (`:370-371`) rather than
    /// an unfiltered one. The padding therefore has to survive this layer.
    #[test]
    fn the_triage_read_folds_without_stripping() {
        let query = MailQuery::from_params(&params(&[("triage", json(r#""   ""#))]));
        assert_eq!(
            query.criteria(),
            [SearchCriterion::Triage("   ".to_string())]
        );
        assert_eq!(query.echo()["triage"], Value::String("   ".to_string()));
        let folded = MailQuery::from_params(&params(&[("triage", json(r#""NoISe""#))]));
        assert_eq!(
            folded.criteria(),
            [SearchCriterion::Triage("noise".to_string())]
        );
        // Empty and absent are absent (`or ""` then truthiness), unlike the padded case.
        assert!(
            MailQuery::from_params(&params(&[("triage", json(r#""""#))]))
                .criteria()
                .is_empty()
        );
        assert!(MailQuery::from_params(&params(&[])).criteria().is_empty());
    }

    /// The seam's `MailError` arrives as v1's `{"error": str(exc)}` and the layer
    /// adds nothing to it.
    #[test]
    fn a_session_error_passes_through_in_v1s_shape() {
        let h = harness(
            Script {
                search: json(r#"{"error":"socket closed"}"#),
                ..Script::default()
            },
            &[],
            (true, false, false),
        );
        let body = run(&h.cap, "search_email", &params(&[]));
        assert_eq!(body, json(r#"{"error":"socket closed"}"#));
    }

    /// `capability.py:498-516`: the flag is checked before a socket is opened.
    #[test]
    fn an_unconnected_imap_never_opens_a_session() {
        let h = harness(Script::default(), &[], (false, false, false));
        let body = run(&h.cap, "read_email", &params(&[("uid", Value::from(7))]));
        assert_eq!(body, error(ERR_IMAP_NOT_CONNECTED));
        assert_eq!(h.log.peek(|calls| calls.opened), 0);
    }

    /// v1 `_run_imap`'s middle arm (`:502-504`) — and the fact that the failing
    /// open is not retried per tool.
    #[test]
    fn a_session_that_will_not_open_says_so_in_v1s_words() {
        let log = Recorder::default();
        let cap = build(
            seams(&log, &Script::default(), true),
            vault(&[(KEY_SMTP_HOST, "smtp.example.com")]),
            (true, false, false),
            &log,
        );
        let body = run(&cap, "read_email", &params(&[("uid", Value::from(7))]));
        assert_eq!(body, error(ERR_IMAP_OPEN_FAILED));
        assert_eq!(log.peek(|calls| calls.opened), 1);
    }

    // -- calendar: the get(uid, title) widening (ports.rs:452-459, 18f1faa2) ----

    /// v1's `get_event` picks its branch from *which* param the caller set
    /// (`caldav_handler.py:524-532`), and the card advertises `title` (see
    /// `GetEvent::parameters`, beside this handler). So a title-only lookup must arrive as
    /// a title: while the seam took one identifier this searched the UID slot for the word
    /// "Standup" and answered `Event not found (UID: Standup)` where v1 returns the event.
    /// That is the bug `18f1faa2` exists to prevent, so it stays pinned here even though
    /// the branch itself now belongs to the store.
    #[test]
    fn a_title_lookup_arrives_as_a_title_not_a_uid() {
        let h = harness(Script::default(), &[], (false, true, false));
        run(
            &h.cap,
            "get_event",
            &params(&[("title", json(r#""Standup""#))]),
        );
        assert_eq!(
            h.log.peek(|calls| calls.calendar.clone()),
            vec![("get", vec!["".to_string(), "Standup".to_string()])],
        );
    }

    /// Both identifiers travel even when the caller sets both, so v1's precedence (uid
    /// wins, `caldav_handler.py:526`) is applied by the store that owns the lookup rather
    /// than by this layer, and neither empty value silently becomes the other's fallback.
    #[test]
    fn both_identifiers_reach_the_store_and_uid_keeps_priority() {
        let h = harness(Script::default(), &[], (false, true, false));
        run(
            &h.cap,
            "get_event",
            &params(&[
                ("uid", json(r#""a1b2c3""#)),
                ("title", json(r#""Standup""#)),
            ]),
        );
        assert_eq!(
            h.log.peek(|calls| calls.calendar.clone()),
            vec![("get", vec!["a1b2c3".to_string(), "Standup".to_string()])],
        );
    }

    // -- lifecycle: the two doors that read the submit dict ------------------

    /// The last value written to a key, which is the row the next read sees — except
    /// after a wipe that did not keep it, which is why the log is replayed from the
    /// last `delete_all` that dropped this key.
    fn stored(log: &Recorder, key: &str) -> Option<String> {
        log.peek(|calls| {
            let from = calls
                .wipes
                .iter()
                .rev()
                .find(|(_, keep)| !keep.iter().any(|held| held == key))
                .map_or(0, |(at, _)| *at);
            calls
                .stored
                .iter()
                .skip(from)
                .rev()
                .find(|(row, _)| row == key)
                .map(|(_, value)| value.clone())
        })
    }

    /// Every write to a key, in order. The watermark test wants the count and not the
    /// value, because v1 writes it at most once per leg (`capability.py:369-370`).
    fn writes(log: &Recorder, key: &str) -> Vec<String> {
        log.peek(|calls| {
            calls
                .stored
                .iter()
                .filter(|(row, _)| row == key)
                .map(|(_, value)| value.clone())
                .collect()
        })
    }

    /// A capability that has never been configured: the flags down, the vault as
    /// given, and the IMAP seam free to refuse. `configure` is what sets all three.
    fn life(script: Script, credentials: &[(&str, &str)], refuse: bool) -> Harness {
        let log = Recorder::default();
        let cap = build(
            seams(&log, &script, refuse),
            vault(credentials),
            (false, false, false),
            &log,
        );
        Harness { cap, log }
    }

    #[test]
    fn configure_demands_an_address_and_a_secret() {
        let h = life(Script::default(), &[], false);
        assert_eq!(
            h.cap
                .configure(&Map::new())
                .err()
                .map(|why| why.to_string()),
            Some(ERR_EMAIL_REQUIRED.to_string())
        );
        // v1's chain is `email or username` (`capability.py:219`), and `or` is
        // truthiness: an empty `email` is not an address, so `username` answers.
        let h = life(Script::default(), &[], false);
        assert_eq!(
            h.cap
                .configure(&params(&[("email", Value::String(String::new()))]))
                .err()
                .map(|why| why.to_string()),
            Some(ERR_EMAIL_REQUIRED.to_string())
        );
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::String(String::new())),
                ("username", Value::from(" dylan@gmail.com ")),
                ("password", Value::from("secret")),
            ]))
            .expect("the fallback key carries the address");
        assert_eq!(
            stored(&h.log, KEY_EMAIL).as_deref(),
            Some("dylan@gmail.com")
        );
        // An empty string under both keys is no address even with a secret in hand:
        // v1 tests the address first (`:221-222`), so the user hears about the email.
        let h = life(Script::default(), &[], false);
        assert_eq!(
            h.cap
                .configure(&params(&[
                    ("email", Value::String(String::new())),
                    ("username", Value::from("   ")),
                    ("password", Value::from("secret")),
                ]))
                .err()
                .map(|why| why.to_string()),
            Some(ERR_EMAIL_REQUIRED.to_string())
        );
        // And the password is the one value v1 does not strip (`:220`).
        let h = life(Script::default(), &[], false);
        assert_eq!(
            h.cap
                .configure(&params(&[("email", Value::from("dylan@gmail.com"))]))
                .err()
                .map(|why| why.to_string()),
            Some(ERR_PASSWORD_REQUIRED.to_string())
        );
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@gmail.com")),
                ("password", Value::from("  spaced  ")),
            ]))
            .expect("a spaced password is still a password");
        assert_eq!(stored(&h.log, KEY_PASSWORD).as_deref(), Some("  spaced  "));
    }

    /// The whole row set for a built-in account, in v1's write order
    /// (`capability.py:137-158` then `:237`), including the two `{username}` URLs and
    /// the space after every comma in the protocol list. The submitted host is a lie
    /// that v1 ignores: the table wins (`:112-114`).
    #[test]
    fn a_known_provider_is_stored_from_the_table_and_not_from_the_dict() {
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@gmail.com")),
                ("password", Value::from("app-pass")),
                ("imap_host", Value::from("elsewhere.example")),
                ("imap_port", Value::from(1143)),
            ]))
            .expect("Google resolves, so the probe runs");
        assert_eq!(
            h.log.peek(|calls| calls.stored.clone()),
            vec![
                (KEY_EMAIL.to_string(), "dylan@gmail.com".to_string()),
                (KEY_PASSWORD.to_string(), "app-pass".to_string()),
                (KEY_PROVIDER.to_string(), "Google".to_string()),
                (KEY_IMAP_HOST.to_string(), "imap.gmail.com".to_string()),
                (KEY_IMAP_PORT.to_string(), "993".to_string()),
                (KEY_IMAP_TLS.to_string(), "1".to_string()),
                (KEY_SMTP_HOST.to_string(), "smtp.gmail.com".to_string()),
                (KEY_SMTP_PORT.to_string(), "465".to_string()),
                (KEY_SMTP_TLS.to_string(), "1".to_string()),
                (
                    KEY_CALDAV_URL.to_string(),
                    "https://www.google.com/calendar/dav/dylan@gmail.com/user".to_string()
                ),
                (
                    KEY_CARDDAV_URL.to_string(),
                    "https://www.googleapis.com/carddav/v1/principals/dylan@gmail.com/lists/default/".to_string()
                ),
                (
                    KEY_PROTOCOLS.to_string(),
                    "[\"imap\", \"caldav\", \"carddav\"]".to_string()
                ),
            ]
        );
        assert_eq!(h.log.peek(|calls| calls.deleted), 0);
        assert!(h.cap.is_connected());
    }

    /// The custom branch (`capability.py:137-158`): host stripped, ports as submitted,
    /// `imap_tls: "no"` off and `smtp_tls: true` on — Python's `str().lower()`, which
    /// is why `false` is off and `None` is on (`capability.rs::py_text`). No SMTP host
    /// means no SMTP rows at all (`:145-148`), which is what later makes
    /// `smtp_creds` answer v1's `SMTP not configured…` (`:455`).
    #[test]
    fn a_custom_provider_is_stored_from_what_was_submitted() {
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@acme.example")),
                ("password", Value::from("secret")),
                ("imap_host", Value::from(" mail.acme.example ")),
                ("imap_port", Value::from("143")),
                ("imap_tls", Value::from("no")),
                ("smtp_port", Value::from(25)),
                ("smtp_tls", Value::from(true)),
                (
                    "caldav_url",
                    Value::from("https://caldav.acme.example/{username}/"),
                ),
                ("carddav_url", Value::from("   ")),
            ]))
            .expect("a custom host is a provider");
        assert_eq!(
            h.log.peek(|calls| calls.stored.clone()),
            vec![
                (KEY_EMAIL.to_string(), "dylan@acme.example".to_string()),
                (KEY_PASSWORD.to_string(), "secret".to_string()),
                (KEY_PROVIDER.to_string(), "Custom".to_string()),
                (KEY_IMAP_HOST.to_string(), "mail.acme.example".to_string()),
                (KEY_IMAP_PORT.to_string(), "143".to_string()),
                (KEY_IMAP_TLS.to_string(), "0".to_string()),
                (
                    KEY_CALDAV_URL.to_string(),
                    "https://caldav.acme.example/dylan@acme.example/".to_string()
                ),
                (
                    KEY_PROTOCOLS.to_string(),
                    "[\"imap\", \"caldav\"]".to_string()
                ),
            ]
        );
        // A blank url is no url: stripped to "" then `or None` (`:133-134`), so no
        // carddav row is written and no carddav leg is ever probed.
        assert_eq!(stored(&h.log, KEY_CARDDAV_URL), None);
        assert_eq!(stored(&h.log, KEY_SMTP_HOST), None);
        // With a host in hand the same submit does write the two SMTP rows, and
        // `smtp_tls: true` is on because Python's `str(True).lower()` is "true".
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@acme.example")),
                ("password", Value::from("secret")),
                ("imap_host", Value::from("mail.acme.example")),
                ("smtp_host", Value::from(" smtp.acme.example ")),
                ("smtp_port", Value::from(25)),
                ("smtp_tls", Value::from(true)),
            ]))
            .expect("a custom host with a smtp host is a provider");
        assert_eq!(
            stored(&h.log, KEY_SMTP_HOST).as_deref(),
            Some("smtp.acme.example")
        );
        assert_eq!(stored(&h.log, KEY_SMTP_PORT).as_deref(), Some("25"));
        assert_eq!(stored(&h.log, KEY_SMTP_TLS).as_deref(), Some("1"));
        assert_eq!(stored(&h.log, KEY_IMAP_TLS).as_deref(), Some("1"));
        assert_eq!(stored(&h.log, KEY_IMAP_PORT).as_deref(), Some("993"));
    }

    #[test]
    fn an_unsupported_address_names_the_four_it_knows() {
        let h = life(Script::default(), &[], false);
        assert_eq!(
            h.cap
                .configure(&params(&[
                    ("email", Value::from("dylan@acme.example")),
                    ("password", Value::from("secret")),
                ]))
                .err()
                .map(|why| why.to_string()),
            Some(
                "[mail] Unsupported provider for 'dylan@acme.example'. \
                 Supported: Google, Apple, Yahoo, Outlook. \
                 For custom servers, pass imap_host."
                    .to_string()
            )
        );
        // v1 raises before it stores anything (`:226` precedes `:227`).
        assert_eq!(h.log.peek(|calls| calls.stored.len()), 0);
    }

    /// Python's two `int()` failures, in Python's words, because the caller sees them:
    /// a non-numeric string is a `ValueError` naming the text and a present `null` is a
    /// `TypeError` naming the type (P2). Both leave the vault untouched.
    #[test]
    fn a_port_that_is_not_a_number_dies_in_pythons_words() {
        let h = life(Script::default(), &[], false);
        assert_eq!(
            h.cap
                .configure(&params(&[
                    ("email", Value::from("dylan@acme.example")),
                    ("password", Value::from("secret")),
                    ("imap_host", Value::from("mail.acme.example")),
                    ("imap_port", Value::from("imaps")),
                ]))
                .err()
                .map(|why| why.to_string()),
            Some("invalid literal for int() with base 10: 'imaps'".to_string())
        );
        assert_eq!(h.log.peek(|calls| calls.stored.len()), 0);
        let h = life(Script::default(), &[], false);
        assert_eq!(
            h.cap
                .configure(&params(&[
                    ("email", Value::from("dylan@acme.example")),
                    ("password", Value::from("secret")),
                    ("imap_host", Value::from("mail.acme.example")),
                    ("smtp_port", Value::Null),
                ]))
                .err()
                .map(|why| why.to_string()),
            Some(
                "int() argument must be a string, a bytes-like object or a real number, not 'NoneType'"
                    .to_string()
            )
        );
    }

    #[test]
    fn every_failing_probe_wipes_the_account_and_says_so() {
        let h = life(Script::default(), &[], true);
        assert_eq!(
            h.cap
                .configure(&params(&[
                    ("email", Value::from("dylan@acme.example")),
                    ("password", Value::from("secret")),
                    ("imap_host", Value::from("mail.acme.example")),
                ]))
                .err()
                .map(|why| why.to_string()),
            Some(
                "[mail] All protocol probes failed for 'dylan@acme.example'. \
                 Check credentials and ensure app passwords are enabled."
                    .to_string()
            )
        );
        // `:231` deletes every row, so a refused setup leaves nothing half-written.
        assert_eq!(h.log.peek(|calls| calls.deleted), 1);
        assert_eq!(stored(&h.log, KEY_EMAIL), None);
        assert!(!h.cap.is_connected());
        // v1 tries the IMAP seam once and no door at all for the absent DAV legs.
        assert_eq!(h.log.peek(|calls| calls.opened), 1);
    }

    /// The parity trap, kept as a test rather than as a fix: with a wrong password v1
    /// still reports CalDAV and CardDAV alive, because its two DAV legs are presence
    /// tests (P1 for CalDAV; the CardDAV verdict is discarded by the seam). The IMAP
    /// leg is the only one that can fail, and the capability comes up without it.
    #[test]
    fn a_refused_imap_leaves_the_two_dav_legs_as_v1_left_them() {
        let h = life(Script::default(), &[], true);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@gmail.com")),
                ("password", Value::from("wrong")),
            ]))
            .expect("v1 refuses only when every leg is dead");
        assert_eq!(
            stored(&h.log, KEY_PROTOCOLS).as_deref(),
            Some("[\"caldav\", \"carddav\"]")
        );
        assert!(!h.cap.inner.protocols.imap());
        assert!(h.cap.inner.protocols.caldav());
        assert!(h.cap.inner.protocols.carddav());
        assert!(h.cap.is_connected());
        assert_eq!(h.log.peek(|calls| calls.deleted), 0);
        assert!(
            !h.cap
                .get_tools()
                .iter()
                .any(|tool| tool.name == "search_email")
        );
        assert!(
            h.cap
                .get_tools()
                .iter()
                .any(|tool| tool.name == "list_events")
        );
    }

    /// P7, and the reason the CalDAV leg is not a network test: `caldav_handler.open_client`
    /// (`:151-157`) constructs `caldav.DAVClient`, and caldav 3.7.0 opens **no socket** in
    /// that constructor (`socket.socket.connect` spied around it on the shipped venv: zero
    /// connects; `principal()` is what raises). So v1's flag comes up on URL presence alone
    /// and a wrong password still brings it up. Asserted here as the doors that are *not*
    /// asked: the probe may not read the store, may not run the monitor leg, and — this
    /// address offers no CardDAV — may not reach a carddav door at all (`capability.py:198`).
    #[test]
    fn the_caldav_flag_costs_no_connection_at_all() {
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@acme.example")),
                ("password", Value::from("secret")),
                ("imap_host", Value::from("mail.acme.example")),
                ("caldav_url", Value::from("https://dav.acme.example/")),
            ]))
            .expect("the imap leg opens, so configure is not a total failure");
        assert!(h.cap.inner.protocols.caldav());
        assert_eq!(
            stored(&h.log, KEY_PROTOCOLS).as_deref(),
            Some("[\"imap\", \"caldav\"]")
        );
        assert!(
            h.log.peek(|calls| calls.calendar.is_empty()),
            "a caldav probe must not read the store"
        );
        assert!(
            h.log.peek(|calls| calls.synced.is_empty()),
            "a caldav probe must not run the monitor leg"
        );
        assert!(
            h.log.peek(|calls| calls.probed.is_empty()),
            "no carddav offer, so v1's `if provider.carddav_url:` never asks"
        );
    }

    /// P13, the opposite case: the CardDAV arm does probe, and `capability.py:204` consumes
    /// the answer, so a refusal has to take the group out of the row `connect()` gates on
    /// (`:253`) and out of the flags — while `MailMonitor::sync` stays unasked, because
    /// opening the address book during a probe is v1's *monitor* leg (`:421-431`) and not
    /// this one.
    ///
    /// `None` is the seam as it stands: `CarddavContacts` keeps its verdict on an inherent
    /// `open` (`carddav.rs:423-434`) and its trait method discards it (`carddav.rs:633-640`),
    /// so the door answers nothing and the offer keeps the flag — divergence 1, pinned here
    /// so that when the header's one-liner lands, this test names the verdict that changed.
    #[test]
    fn the_carddav_verdict_feeds_the_stored_row() {
        for (verdict, expected) in [
            (Some(true), "[\"imap\", \"caldav\", \"carddav\"]"),
            (Some(false), "[\"imap\", \"caldav\"]"),
            (None, "[\"imap\", \"caldav\", \"carddav\"]"),
        ] {
            let script = Script {
                probe: verdict,
                ..Default::default()
            };
            let h = life(script, &[], false);
            h.cap
                .configure(&params(&[
                    ("email", Value::from("dylan@acme.example")),
                    ("password", Value::from("secret")),
                    ("imap_host", Value::from("mail.acme.example")),
                    // Both DAV offers, so the row is the full three-leg ladder and its
                    // order is the probe order the lane owner sees (P10).
                    ("caldav_url", Value::from("https://dav.acme.example/")),
                    (
                        "carddav_url",
                        Value::from("https://dav.acme.example/cards/"),
                    ),
                ]))
                .expect("imap and caldav are enough to survive configure");
            assert_eq!(
                stored(&h.log, KEY_PROTOCOLS).as_deref(),
                Some(expected),
                "verdict {verdict:?}"
            );
            assert_eq!(
                h.cap.inner.protocols.carddav(),
                verdict != Some(false),
                "verdict {verdict:?}"
            );
            assert!(
                h.cap.inner.protocols.imap() && h.cap.inner.protocols.caldav(),
                "a dead carddav costs carddav alone, verdict {verdict:?}"
            );
            assert_eq!(
                h.log.peek(|calls| calls.synced.len()),
                0,
                "the probe leg never opens the address book, verdict {verdict:?}"
            );
            // How many times the door is asked is itself v1's behaviour, and the refused
            // case is the interesting one: `_probe_protocols` asks once (`:228`), writes the
            // survivors to `mail:protocols` (`:236`), and the ladder inside `connect()`
            // (`:274-325`) then gates each leg on `"carddav" in protocols` (`:308`) — so a
            // group the first pass dropped is **never asked again**, while one that survived
            // is asked twice. A second refusal on the same configure would therefore be
            // invisible in v1 and is invisible here.
            let asks = h.log.peek(|calls| calls.probed.clone());
            assert_eq!(
                asks.len(),
                usize::from(verdict != Some(false)) + 1,
                "verdict {verdict:?}: a dropped group is not re-asked"
            );
            assert!(
                asks.iter().all(|(_, _, _, answered)| *answered == verdict),
                "verdict {verdict:?}"
            );
        }
    }

    /// P14 and P15, pinned apart because a later reader will try to merge them. The submit
    /// ladder refuses `"0"`/`"false"`/`"no"` (`capability.py:129`, `:132`) and normalises
    /// what it writes to `"1"`/`"0"` (`:144`, `:148`); the stored reads are then *two more*
    /// rules — `imap_tls != "0"` (`:99`, ported in the closed `connect.rs:167`, where a
    /// stored `"false"` means TLS **on**) and `smtp_tls == "1"` (`:102`, `:460`, ported in
    /// this file's `smtp_creds`, where anything but the single character `1` means **off**).
    /// Nothing here rewrites a row it did not author.
    #[test]
    fn a_stored_false_and_a_submitted_false_are_not_the_same_flag() {
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@acme.example")),
                ("password", Value::from("secret")),
                ("imap_host", Value::from("mail.acme.example")),
                ("imap_tls", Value::from("false")),
                ("smtp_host", Value::from("smtp.acme.example")),
                ("smtp_tls", Value::from("0")),
            ]))
            .expect("the imap leg opens");
        assert_eq!(stored(&h.log, KEY_IMAP_TLS).as_deref(), Some("0"));
        assert_eq!(stored(&h.log, KEY_SMTP_TLS).as_deref(), Some("0"));

        let h = up(
            Script::default(),
            &[
                (KEY_EMAIL, "dylan@acme.example"),
                (KEY_PASSWORD, "secret"),
                (KEY_SMTP_HOST, "smtp.acme.example"),
                (KEY_SMTP_PORT, "0"),
                (KEY_SMTP_TLS, "false"),
            ],
            (true, false, false),
            false,
        );
        let creds = h
            .cap
            .inner
            .smtp_creds()
            .expect("v1 builds creds as soon as the host is there (:455-457)");
        assert_eq!(creds.port, 0, "P15: a stored \"0\" is port zero, not 587");
        assert!(!creds.tls, "P14: `== \"1\"` refuses the word \"false\"");
        assert_eq!(writes(&h.log, KEY_SMTP_TLS).len(), 0);
        assert_eq!(writes(&h.log, KEY_SMTP_PORT).len(), 0);
    }

    /// P3 and P15 on the submit side: an absent port takes v1's default (`:128`, `:131`); a
    /// submitted empty string is `int("")` and dies in Python's words — it is **not** the
    /// default, which is the *stored* rule at `:98`, and merging the two is exactly how a
    /// `"0"` silently becomes `993`; `"0"` is port zero; and Python's inter-digit underscore
    /// is the one coercion this port refuses, stated at `submit_port` and refused here.
    #[test]
    fn an_absent_port_is_the_default_and_an_empty_one_is_pythons_error() {
        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@acme.example")),
                ("password", Value::from("secret")),
                ("imap_host", Value::from("mail.acme.example")),
            ]))
            .expect("imap opens");
        assert_eq!(stored(&h.log, KEY_IMAP_PORT).as_deref(), Some("993"));
        assert_eq!(
            stored(&h.log, KEY_SMTP_PORT).as_deref(),
            None,
            "no smtp host, so no smtp rows at all (P6, `:145-148`)"
        );

        let h = life(Script::default(), &[], false);
        h.cap
            .configure(&params(&[
                ("email", Value::from("dylan@acme.example")),
                ("password", Value::from("secret")),
                ("imap_host", Value::from("mail.acme.example")),
                ("imap_port", Value::from("0")),
            ]))
            .expect("v1 opens a socket on port zero too");
        assert_eq!(stored(&h.log, KEY_IMAP_PORT).as_deref(), Some("0"));

        for refused in ["", "9_93"] {
            let h = life(Script::default(), &[], false);
            assert_eq!(
                h.cap
                    .configure(&params(&[
                        ("email", Value::from("dylan@acme.example")),
                        ("password", Value::from("secret")),
                        ("imap_host", Value::from("mail.acme.example")),
                        ("imap_port", Value::from(refused)),
                    ]))
                    .err()
                    .map(|why| why.to_string()),
                Some(format!(
                    "invalid literal for int() with base 10: '{refused}'"
                )),
                "Python reads {refused:?} the other way, which is stated at submit_port"
            );
            assert_eq!(h.log.peek(|calls| calls.stored.len()), 0);
        }
    }

    /// The `and new_wm` half of v1's `if new_wm and new_wm != watermark:` (`:369`) is what
    /// makes a first empty cycle quiet: a handler answering `{"emails": [], "watermark":
    /// null}` — or `0`, falsy in Python (P2) — writes no row, so the next cycle starts
    /// where this one did, and the leg still reports zero items rather than an error.
    #[test]
    fn an_empty_first_cycle_writes_no_watermark_row() {
        for answer in [
            r#"{"emails":[],"watermark":null}"#,
            r#"{"emails":[],"watermark":0}"#,
        ] {
            let script = Script {
                ingest: json(answer),
                ..Default::default()
            };
            let h = up(script, GOING, (true, false, false), false);
            assert!(h.cap.ingest().is_empty(), "{answer}");
            assert_eq!(writes(&h.log, KEY_WATERMARK).len(), 0, "{answer}");
            assert_eq!(
                h.log.peek(|calls| calls.ingested.clone()),
                vec![None::<i64>],
                "no row means v1's None goes down the seam, not a 0"
            );
        }
    }

    // -- lifecycle: `ingest`, which is the point of the package ---------------

    /// The rows a Gmail account holds after a successful `configure()`, minus the two
    /// that only `ingest` writes. The table wins over the stored urls exactly as it won
    /// over the submitted host above, so those two urls are decoys kept on purpose.
    const GOING: &[(&str, &str)] = &[
        (KEY_EMAIL, "dylan@gmail.com"),
        (KEY_PASSWORD, "app-pass"),
        (KEY_IMAP_HOST, "imap.gmail.com"),
        (KEY_IMAP_PORT, "993"),
        (KEY_CALDAV_URL, "https://decoy.example/dylan@gmail.com/"),
        (
            KEY_CARDDAV_URL,
            "https://decoy.example/dylan@gmail.com/cards/",
        ),
    ];

    /// A capability that came up the way `connect()` leaves it: flags as given, vault
    /// as given, IMAP seam free to refuse.
    fn up(
        script: Script,
        credentials: &[(&str, &str)],
        flags: (bool, bool, bool),
        refuse: bool,
    ) -> Harness {
        let log = Recorder::default();
        let cap = build(
            seams(&log, &script, refuse),
            vault(credentials),
            flags,
            &log,
        );
        Harness { cap, log }
    }

    /// One parsed card, which is what `ContactSource::profiles()` answers with
    /// (`carddav.rs:617-624`).
    fn profile(name: &str, mail: &str) -> Map<String, Value> {
        params(&[("name", Value::from(name)), ("email", Value::from(mail))])
    }

    /// The vault as `GOING` plus one more row.
    fn going_with(row: (&'static str, &'static str)) -> Vec<(&'static str, &'static str)> {
        let mut rows = GOING.to_vec();
        rows.push(row);
        rows
    }

    #[test]
    fn ingest_contributes_nothing_until_a_provider_resolves() {
        // The one gate v1 has (`capability.py:344-345`): a capability that never came
        // up hands the pipeline an empty list and touches no seam.
        let h = life(Script::default(), GOING, false);
        assert!(h.cap.ingest().is_empty());
        assert_eq!(h.log.peek(|calls| calls.ingested.len()), 0);
        assert_eq!(h.log.peek(|calls| calls.calendar.len()), 0);
        assert_eq!(h.log.peek(|calls| calls.profiles), 0);
        // Up and flagged, but the address is nobody's: v1 resolves, finds nothing and
        // returns before the first leg (`:350-352`).
        let h = up(
            Script::default(),
            &[(KEY_EMAIL, "dylan@nowhere.example")],
            (true, true, true),
            false,
        );
        assert!(h.cap.ingest().is_empty());
        assert_eq!(h.log.peek(|calls| calls.ingested.len()), 0);
        // No address at all is the same door: an empty host resolves nothing either.
        let h = up(Script::default(), &[], (true, true, true), false);
        assert!(h.cap.ingest().is_empty());
        assert_eq!(h.log.peek(|calls| calls.opened), 0);
    }

    #[test]
    fn the_imap_leg_hands_the_stored_uid_down_and_moves_it() {
        let script = Script {
            ingest: json!({
                "emails": [
                    {"uid": "141", "subject": "Bout week", "from_addr": "coach@acme.example"},
                    {"uid": "142", "subject": "Gym", "from_addr": "gym@acme.example"},
                ],
                "watermark": 142,
            }),
            ..Default::default()
        };
        let h = up(
            script,
            &going_with((KEY_WATERMARK, "100")),
            (true, false, false),
            false,
        );
        let items = h.cap.ingest();
        // v1's return is the flat list, in the handler's order (`:368`) — no envelope.
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0].get("uid").and_then(Value::as_str),
            Some("141"),
            "the first item is the first email, not a wrapper"
        );
        // …asked with the stored row read as an integer, because `:357` is `int(raw)`.
        assert_eq!(h.log.peek(|calls| calls.ingested.clone()), vec![Some(100)]);
        // …and the watermark moved once and only once (`:369-370`).
        assert_eq!(writes(&h.log, KEY_WATERMARK), vec!["142".to_string()]);
    }

    /// v1's `if new_wm and new_wm != watermark` (`:369-370`) has two falsy traps: `0` moves
    /// nothing even from no row at all (P2), and an answer equal to the stored row is
    /// not written again.
    #[test]
    fn a_watermark_that_did_not_move_is_never_rewritten() {
        for (answer, stored_at, moved) in [
            (json!({"watermark": 0}), None, 0usize),
            (json!({"watermark": Value::Null}), None, 0),
            (json!({"watermark": 100}), Some("100"), 0),
            (json!({"watermark": 0}), Some("100"), 0),
            (json!({"watermark": 142}), Some("100"), 1),
            (json!({"emails": []}), None, 0),
        ] {
            let script = Script {
                ingest: answer.clone(),
                ..Default::default()
            };
            let rows = match stored_at {
                Some(row) => going_with((KEY_WATERMARK, row)),
                None => GOING.to_vec(),
            };
            let h = up(script, &rows, (true, false, false), false);
            assert!(h.cap.ingest().is_empty(), "bare answer: {answer}");
            assert_eq!(
                writes(&h.log, KEY_WATERMARK).len(),
                moved,
                "watermark {answer} from {stored_at:?}"
            );
            // The leg was still asked, with `None` where v1 has no row (`:357`).
            assert_eq!(h.log.peek(|calls| calls.ingested.len()), 1);
        }
    }

    #[test]
    fn an_unparsable_watermark_row_skips_the_whole_leg() {
        // `int(watermark_raw)` raises *inside* the leg (`:357`), and the leg's own
        // `except` (`:376-377`) swallows it: no handler call, no items, no move.
        let script = Script {
            ingest: json!({"emails": [{"uid": "1", "subject": "s"}], "watermark": 9}),
            ..Default::default()
        };
        let h = up(
            script,
            &going_with((KEY_WATERMARK, "not-a-number")),
            (true, false, false),
            false,
        );
        assert!(h.cap.ingest().is_empty());
        assert_eq!(h.log.peek(|calls| calls.ingested.len()), 0);
        // Nothing was written, so the row keeps the value that broke it: v1's leg
        // cannot repair a watermark it could not read (`:369-370` is never reached).
        assert_eq!(writes(&h.log, KEY_WATERMARK).len(), 0);
    }

    #[test]
    fn a_refused_leg_costs_only_its_own_items() {
        // v1 wraps all three legs separately (`:377`, `:389`, `:401`), so a dead IMAP
        // and a dead CalDAV still deliver the cards.
        let script = Script {
            ingest: json!({"error": "socket died"}),
            calendar: json!({"error": "401 Unauthorized"}),
            profiles: vec![profile("Coach", "coach@acme.example")],
            ..Default::default()
        };
        let h = up(script, GOING, (true, true, true), false);
        let items = h.cap.ingest();
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].get("name").and_then(Value::as_str),
            Some("Coach"),
            "the third leg still ran after the first two failed"
        );
        assert_eq!(writes(&h.log, KEY_WATERMARK).len(), 0);
        assert_eq!(
            h.log.peek(|calls| calls.ingested.clone()),
            vec![None::<i64>]
        );
        assert_eq!(h.log.peek(|calls| calls.calendar.len()), 1);
    }

    #[test]
    fn the_caldav_leg_asks_for_thirty_days_either_side_of_now() {
        let script = Script {
            calendar: json!({"events": [{"uid": "e1", "title": "Weigh-in"}]}),
            ..Default::default()
        };
        let before = utc_now().as_second();
        let h = up(script, GOING, (false, true, false), false);
        let items = h.cap.ingest();
        let after = utc_now().as_second();
        assert_eq!(items.len(), 1);
        let calls = h.log.peek(|calls| calls.calendar.clone());
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "list");
        let bounds = &calls[0].1;
        // Both bounds are UTC instants and both are the handler's window
        // (`caldav_handler.py:24-25` — 30 and 30, P7), not the list tool's 7 days. Each
        // bound may carry the one second that ticked between the two clock reads inside
        // this call, so both instants are allowed.
        for (bound, days) in [
            (bounds[0].as_str(), -INGEST_PAST_DAYS),
            (bounds[1].as_str(), INGEST_FUTURE_DAYS),
        ] {
            assert_eq!(bound.len(), 20, "instant: {bound}");
            assert!(bound.ends_with('Z'), "instant: {bound}");
            assert!(
                [before, after]
                    .iter()
                    .any(|clock| moment(clock + days * SECONDS_PER_DAY) == *bound),
                "{bound} is not {days} days from now"
            );
        }
    }

    #[test]
    fn the_three_legs_concatenate_in_v1s_order() {
        let script = Script {
            ingest: json!({"emails": [{"uid": "9", "subject": "mail"}], "watermark": 9}),
            calendar: json!({"events": [{"uid": "e", "title": "event"}]}),
            profiles: vec![profile("card", "card@acme.example")],
            ..Default::default()
        };
        let h = up(script, GOING, (true, true, true), false);
        let items = h.cap.ingest();
        // `:368`, then `:387`, then `:399` — mail, events, cards, one flat list.
        assert_eq!(items.len(), 3);
        assert_eq!(
            items[0].get("subject").and_then(Value::as_str),
            Some("mail")
        );
        assert_eq!(items[1].get("title").and_then(Value::as_str), Some("event"));
        assert_eq!(items[2].get("name").and_then(Value::as_str), Some("card"));
        assert_eq!(
            h.log.peek(|calls| calls.indexed.len()),
            0,
            "v1's ingest legs index nothing; only `understand` and the monitor do"
        );
    }

    #[test]
    fn a_flagged_leg_that_is_not_offered_is_never_asked() {
        // The custom account: the stored list claims all three, the provider offers an
        // IMAP host and no urls, so each leg fails the second half of v1's test
        // (`:354`, `:379`, `:391`).
        let script = Script {
            ingest: json!({"emails": [{"uid": "1", "subject": "s"}], "watermark": 1}),
            calendar: json!({"events": [{"uid": "e"}]}),
            profiles: vec![profile("c", "c@d.example")],
            ..Default::default()
        };
        let h = up(
            script,
            &[
                (KEY_EMAIL, "dylan@acme.example"),
                (KEY_PASSWORD, "s"),
                (KEY_IMAP_HOST, "mail.acme.example"),
            ],
            (true, true, true),
            false,
        );
        let items = h.cap.ingest();
        assert_eq!(items.len(), 1);
        assert_eq!(h.log.peek(|calls| calls.calendar.len()), 0);
        assert_eq!(h.log.peek(|calls| calls.profiles), 0);
    }

    #[test]
    fn monitor_carddav_waits_for_its_twelve_cycles() {
        let h = up(Script::default(), GOING, (true, true, true), false);
        for _ in 0..25 {
            h.cap.do_monitor();
        }
        let synced = h.log.peek(|calls| calls.synced.clone());
        // v1 tests `cycle % 12 == 0` *before* the increment (`:444-447`) and starts at
        // zero, so the very first cycle syncs and 25 cycles give three.
        assert_eq!(synced.len(), 3);
        assert_eq!(h.cap.inner.cycle.load(Ordering::Relaxed), 25);
        // The url is the table's with `{username}` filled in (`:423`), not the stored
        // decoy, and it is the only door v1 opens on this path.
        assert_eq!(
            synced[0].0,
            "https://www.googleapis.com/carddav/v1/principals/dylan@gmail.com/lists/default/"
        );
        assert_eq!(synced[0].1, "dylan@gmail.com");
        assert_eq!(synced[0].2, "app-pass");
    }

    #[test]
    fn monitor_reconnects_first_and_spends_no_cycle_without_the_flag() {
        // A cold capability: v1 calls `connect()` itself (`:433-434`) and returns when
        // that fails (`:435-436`), so nothing syncs and — because the increment is
        // after the return (`:447`) — no cycle is spent.
        let h = life(Script::default(), &[], false);
        h.cap.do_monitor();
        assert_eq!(h.log.peek(|calls| calls.synced.len()), 0);
        assert_eq!(h.cap.inner.cycle.load(Ordering::Relaxed), 0);
        assert_eq!(h.log.peek(|calls| calls.deleted), 0);
        assert!(!h.cap.is_connected());
        // Up, but without the carddav flag: thirteen cycles, not one sync (`:444`).
        let h = up(Script::default(), GOING, (true, true, false), false);
        for _ in 0..13 {
            h.cap.do_monitor();
        }
        assert_eq!(h.log.peek(|calls| calls.synced.len()), 0);
        assert_eq!(h.cap.inner.cycle.load(Ordering::Relaxed), 13);
    }

    #[test]
    fn disconnect_wipes_the_rows_so_monitor_cannot_bring_it_back() {
        let h = up(Script::default(), GOING, (true, true, true), false);
        assert!(
            h.cap
                .get_tools()
                .iter()
                .any(|tool| tool.name == "search_email")
        );
        h.cap.disconnect();
        assert!(!h.cap.is_connected());
        assert!(h.cap.get_tools().is_empty());
        assert!(h.cap.ingest().is_empty());
        h.cap.do_monitor();
        // v1 `disconnect` deletes the credentials (`:336`), which is what makes it
        // stick: the reconnect `do_monitor` tries (`:433`) has nothing left to read.
        assert_eq!(h.log.peek(|calls| calls.deleted), 1);
        assert_eq!(h.log.peek(|calls| calls.synced.len()), 0);
        assert_eq!(h.log.peek(|calls| calls.ingested.len()), 0);
    }

    #[test]
    fn connect_clears_the_flags_then_reads_only_what_was_stored() {
        // v1 puts all three flags down before the legs (`:270-272`) and gates each leg
        // on the stored list (`:275`, `:295`, `:308`), so a protocol that died since
        // `configure` loses its tools and a protocol never stored is never tried.
        let mut rows = GOING.to_vec();
        rows.push((KEY_PROTOCOLS, "[\"imap\"]"));
        let h = up(Script::default(), &rows, (true, true, true), false);
        assert!(h.cap.connect());
        assert!(h.cap.inner.protocols.imap());
        assert!(!h.cap.inner.protocols.caldav());
        assert!(!h.cap.inner.protocols.carddav());
        // The IMAP seam is the only door the stored list allows, and it is opened once.
        assert_eq!(h.log.peek(|calls| calls.opened), 1);
        // A row that is not JSON is v1's `parse_json_column(default = [])`, so this is
        // the "no protocols stored" return (`:259-261`): false, and no seam opened.
        let mut rows = GOING.to_vec();
        rows.push((KEY_PROTOCOLS, "imap"));
        let h = up(Script::default(), &rows, (true, true, true), false);
        assert!(!h.cap.connect());
        assert_eq!(h.log.peek(|calls| calls.opened), 0);
        // Kept, not fixed: v1's three early returns (`:255-268`) all sit above the
        // line that clears the flags (`:270-272`), so a connect that gives up early
        // leaves the previous session's flags standing. Only `disconnect` (`:329-334`)
        // takes them down, and the row set is what makes a restart succeed.
        assert!(h.cap.inner.protocols.carddav());
        assert!(h.cap.is_connected());
    }

    /// P10 and P12 together: v1 does not re-validate the row, it asks Python's `in` of
    /// whatever came back, and `in` means a different thing on each shape. A list
    /// compares elements, a dict compares keys, a string is a substring test, and a
    /// number is the one case where the port cannot follow v1 out of `connect()`.
    #[test]
    fn a_protocols_row_is_read_as_pythons_in_and_not_as_a_list_only() {
        for (row, imap_up) in [
            ("[\"imap\"]", true),
            ("[\"caldav\", \"imap\"]", true),
            ("[\"caldav\"]", false),
            ("[1, 2]", false),
            ("{\"imap\": 1}", true),
            ("\"imap,caldav\"", true),
            ("\"smtp\"", false),
            ("5", false),
        ] {
            let mut rows = GOING.to_vec();
            rows.push((KEY_PROTOCOLS, row));
            let h = up(Script::default(), &rows, (true, true, true), false);
            let answered = h.cap.connect();
            let flags = &h.cap.inner.protocols;
            assert_eq!(flags.imap(), imap_up, "row {row}");
            // v1's return is `any([self._imap_ok, self._caldav_ok, self._carddav_ok])`
            // (`:320-321`), and Google answers both DAV legs, so every row here comes
            // up unless it names no protocol at all.
            assert_eq!(
                answered,
                flags.imap() || flags.caldav() || flags.carddav(),
                "row {row}"
            );
            // The list is the only shape v1 ever writes; every other one still clears
            // the flags first (`:270-272`), so nothing survives a truthy row that names
            // no live protocol.
            assert_eq!(h.log.peek(|calls| calls.deleted), 0, "row {row}");
        }
        // Falsy rows are the other door: v1 returns before the flags are touched
        // (`:261-262`), so a session that was up stays up until something else takes
        // it down.
        for row in ["", "[]", "{}", "null", "false", "0", "imap", "not json"] {
            let mut rows = GOING.to_vec();
            rows.push((KEY_PROTOCOLS, row));
            let h = up(Script::default(), &rows, (true, true, true), false);
            assert!(!h.cap.connect(), "row {row}");
            assert!(h.cap.inner.protocols.carddav(), "row {row} keeps the flag");
            assert_eq!(h.log.peek(|calls| calls.opened), 0, "row {row}");
        }
    }
}
// ---------------------------------------------------------------------------
// The tool surface — v1 `get_tools` and the IMAP-shaped half of it
// ---------------------------------------------------------------------------

/// One v1 tool declaration plus its handler (`capability.py:517-545`,
/// `:699-866`). v1 keeps these as dicts built by four `_build_*_tools` methods
/// whose only difference is which protocol flag gates them; a tool is a type
/// here, so the gate is a method on the type (`group`) and the schema is derived
/// from the same declaration the handler reads. Nothing matches on a tool's name.
pub trait MailTool: Send + Sync + 'static {
    /// v1 `"name"` — also the `ToolHandler` name `dispatch` looks up.
    fn name(&self) -> &'static str;

    /// v1 `"description"`.
    fn description(&self) -> &'static str;

    /// Which protocol flag puts this tool on the list (`capability.py:1033-1045`).
    fn group(&self) -> ToolGroup;

    /// v1 `"timeout"`. `agent::capability::ToolHandler` has no field for it, so
    /// the number rides on the declaration the way home/mod.rs:479-489 carries it
    /// — see the report's seam-gap list.
    fn seconds(&self) -> u64;

    /// v1 `parameters["properties"]` and `["required"]`, in v1's key order.
    fn properties(&self) -> Map<String, Value>;

    fn required(&self) -> Vec<&'static str> {
        Vec::new()
    }

    /// v1's second gate: `_build_smtp_tools` returns nothing at all when
    /// `mail:smtp_host` is absent (`capability.py:700-702`), even though IMAP is
    /// connected. The flag check is [`MailTool::group`]; this is what a flag does
    /// not cover.
    fn offered(&self, _inner: &MailInner) -> bool {
        true
    }

    /// The handler body. `params` is what v1's handler receives as `params`.
    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value;

    /// v1's whole `parameters` dict. The template method deliberately has no
    /// hook: a tool cannot produce a schema that is missing `type: object`, and
    /// `required` is emitted only when non-empty because v1's dict omits the key
    /// rather than sending `[]` (`capability.py:724-725` vs `:838`).
    #[must_use]
    fn parameters(&self) -> Map<String, Value> {
        let mut schema = Map::new();
        schema.insert("type".to_string(), Value::String("object".to_string()));
        schema.insert("properties".to_string(), Value::Object(self.properties()));
        if !self.required().is_empty() {
            schema.insert(
                "required".to_string(),
                Value::Array(
                    self.required()
                        .into_iter()
                        .map(|key| Value::String(key.to_string()))
                        .collect(),
                ),
            );
        }
        schema
    }

    /// The `ToolHandler` the dispatch path runs. `dispatch` calls the handler with
    /// the params map and ignores the return type of everything but the JSON, so
    /// the only work here is capturing the state the v1 bound method closed over.
    #[must_use]
    fn handler(self: Arc<Self>, inner: &Arc<MailInner>) -> Handler {
        let state = Arc::clone(inner);
        Arc::new(
            move |params: &Map<String, Value>,
                  _telemetry: Option<&Value>,
                  _kwargs: &Map<String, Value>| { self.handle(&state, params) },
        )
    }

    /// The three fields `agent::capability::ToolHandler` has. v1's dict has five:
    /// `description` and `timeout` have no field to land on, so they stay on this
    /// declaration for the card-rendering wave — the same fork
    /// `capabilities/home/mod.rs:479-489` records for home.
    #[must_use]
    fn spec(self: Arc<Self>, inner: &Arc<MailInner>) -> ToolHandler {
        let name = self.name().to_string();
        let parameters = self.parameters();
        ToolHandler {
            name,
            handler: self.handler(inner),
            parameters,
        }
    }
}

/// v1's three protocol flags, which decide which of the four builder methods run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolGroup {
    /// `_build_imap_tools` (`capability.py:775`), which itself begins with
    /// `_build_smtp_tools` (`:699`) — so the send trio is on the IMAP flag, not a
    /// fourth one, and is additionally dropped when `mail:smtp_host` is absent.
    Imap,
    /// `_build_caldav_tools` (`capability.py:870`).
    CalDav,
    /// `_build_carddav_tools` (`capability.py:996`).
    CardDav,
}

/// v1's `parameters["properties"]` entries are hand-written dicts with a fixed
/// shape — `{"type": T, "description": D}` — so they are built here rather than
/// through [`crate::capabilities::base::Field`], which adds `enum`/`default` keys
/// v1 only ever writes for the CalDAV tools.
fn property(kind: &str, name: &str, description: &str) -> (String, Value) {
    let mut entry = Map::new();
    entry.insert("type".to_string(), Value::String(kind.to_string()));
    entry.insert(
        "description".to_string(),
        Value::String(description.to_string()),
    );
    (name.to_string(), Value::Object(entry))
}

fn text(name: &str, description: &str) -> (String, Value) {
    property("string", name, description)
}

fn number(name: &str, description: &str) -> (String, Value) {
    property("integer", name, description)
}

fn flag(name: &str, description: &str) -> (String, Value) {
    property("boolean", name, description)
}

fn paths(name: &str, description: &str) -> (String, Value) {
    let mut item = Map::new();
    item.insert("type".to_string(), Value::String("string".to_string()));
    let mut entry = Map::new();
    entry.insert("type".to_string(), Value::String("array".to_string()));
    entry.insert("items".to_string(), Value::Object(item));
    entry.insert(
        "description".to_string(),
        Value::String(description.to_string()),
    );
    (name.to_string(), Value::Object(entry))
}

fn properties(entries: Vec<(String, Value)>) -> Map<String, Value> {
    entries.into_iter().collect()
}

/// v1's `_K_EMAIL`-derived `from_addr` is not a param, and neither is anything
/// else the capability reads from the vault; these are the strings v1 writes into
/// the schema verbatim (`capability.py:706-866`).
const DESC_RECIPIENT: &str = "Recipient email address";
const DESC_SUBJECT: &str = "Email subject line";
const DESC_BODY: &str = "Plain-text email body";
const DESC_CC: &str = "CC recipient email address";
const DESC_IN_REPLY_TO: &str = "Message-ID for threading this as a reply";
const DESC_ATTACHMENTS: &str = "absolute file paths to attach";
const DESC_UID: &str = "IMAP UID of the email";

/// Runs the v1 `_run_imap` ladder (`capability.py:498-516`): the flag, then the
/// session, then the call. A seam that hands back `None` is v1's
/// `_open_imap_client()` returning `None` — same text, same shape.
fn with_session<R>(inner: &MailInner, run: R) -> Value
where
    R: FnOnce(&dyn ImapSession) -> Value,
{
    if !inner.protocols.imap() {
        return error(ERR_IMAP_NOT_CONNECTED);
    }
    let Some(session) = inner.seams.imap.open() else {
        return error(ERR_IMAP_OPEN_FAILED);
    };
    run(session.as_ref())
}

/// v1 `_th_manage_email` needs no extra state, but every IMAP-shaped tool goes
/// through the same two guards, so the guard is a function and not a line each
/// handler may forget.
fn uid_param(params: &Map<String, Value>) -> String {
    match params.get("uid") {
        Some(Value::String(uid)) => uid.clone(),
        Some(uid) => uid.to_string(),
        None => String::new(),
    }
}

// --- search_email -----------------------------------------------------------

/// The query the capability builds from the tool params: v1's filters, in the order
/// v1 appends the criteria (`imap_handler.py:335-355`), each holding the value **as
/// the caller wrote it**. It exists because the param reads are the capability's half
/// of v1's `search` (`:331-336`, `:358`) — strip, truthiness, lower-case `triage` —
/// while the criteria themselves belong to the seam ([`SearchCriterion`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MailQuery(Vec<SearchCriterion>);

impl MailQuery {
    /// v1 `search`'s param reads (`:331-336`, `:358`): every string is stripped,
    /// `unanswered` is truthiness, `triage` is lower-cased.
    #[must_use]
    pub fn from_params(params: &Map<String, Value>) -> Self {
        let mut terms = Vec::new();
        if let Some(sender) = param_text(params, "sender") {
            terms.push(SearchCriterion::Sender(sender));
        }
        if let Some(subject) = param_text(params, "subject") {
            terms.push(SearchCriterion::Subject(subject));
        }
        if let Some(keyword) = param_text(params, "keyword") {
            terms.push(SearchCriterion::Keyword(keyword));
        }
        if let Some(date_from) = param_text(params, "date_from") {
            terms.push(SearchCriterion::DateFrom(date_from));
        }
        if let Some(date_to) = param_text(params, "date_to") {
            terms.push(SearchCriterion::DateTo(date_to));
        }
        if params
            .get("unanswered")
            .is_some_and(|value| !value.is_null() && value.as_bool() != Some(false))
        {
            terms.push(SearchCriterion::Unanswered);
        }
        // v1 folds this one and does not strip it (`:353`), the only difference
        // between `triage` and the other five reads.
        if let Some(triage) = param_folded(params, "triage") {
            terms.push(SearchCriterion::Triage(triage));
        }
        Self(terms)
    }

    /// What [`ImapSession::search`] is handed: every filter the caller typed that
    /// survived the strip, in v1's order — `triage` included. It is not a wire
    /// criterion (`imap_handler.py:353-355`), but the handler filters the rows with it
    /// (`:370-371`) and echoes it (`:355`), so it travels on the seam and the seam is
    /// what keeps it off the `SEARCH` line.
    #[must_use]
    pub fn criteria(&self) -> &[SearchCriterion] {
        &self.0
    }

    /// v1's `query` dict as the params alone account for it (`:337-355`): one key per
    /// filter that survived the strip, the dates **verbatim** because v1 writes the
    /// param into the dict and a rendered form only beside it on the wire (`:345-346`),
    /// `unanswered` as a bare `true` (`:352`), `triage` lower-cased (`:353-355`).
    /// The handler returns its own echo over the seam, so this is the builder's view of
    /// the same dict — it pins the param reads here, where they are decided.
    #[must_use]
    pub fn echo(&self) -> Map<String, Value> {
        let mut echo = Map::new();
        for term in &self.0 {
            match term {
                SearchCriterion::Unanswered if term.is_criterion() => {
                    echo.insert(term.key().to_string(), Value::Bool(true));
                }
                // Not a criterion — `is_criterion` is the wire test — and yet echoed,
                // because v1 writes the folded filter into `query` at `:355` before it
                // ever filters a row with it.
                SearchCriterion::Triage(value) if !value.is_empty() => {
                    echo.insert(term.key().to_string(), Value::String(value.clone()));
                }
                SearchCriterion::Sender(_)
                | SearchCriterion::Subject(_)
                | SearchCriterion::Keyword(_)
                | SearchCriterion::DateFrom(_)
                | SearchCriterion::DateTo(_)
                    if term.is_criterion() =>
                {
                    echo.insert(
                        term.key().to_string(),
                        Value::String(value_of(term).to_string()),
                    );
                }
                _ => {}
            }
        }
        echo
    }
}

/// The text a filter carries; empty for [`SearchCriterion::Unanswered`], which is a
/// bare keyword on the wire (`imap_handler.py:350-352`). `ports.rs` keeps the enum to
/// the two tests v1 makes of a param — `key` and `is_criterion` — so the accessor the
/// echo needs lives here, as a `match`, and not as a stringly-typed field.
fn value_of(criterion: &SearchCriterion) -> &str {
    match criterion {
        SearchCriterion::Sender(value)
        | SearchCriterion::Subject(value)
        | SearchCriterion::Keyword(value)
        | SearchCriterion::DateFrom(value)
        | SearchCriterion::DateTo(value)
        | SearchCriterion::Triage(value) => value,
        SearchCriterion::Unanswered => "",
    }
}

/// v1 reads `triage` as `(cast(str, params.get("triage")) or "").lower()`
/// (`imap_handler.py:353`): folded, and — unlike the other five params — **not
/// stripped**. A caller who sends three spaces gets a filter that matches no label and
/// answers an empty listing (`:370-371`), not an absent filter, so the padding has to
/// survive this read and reach the handler, which is where v1 applies it.
#[must_use]
pub fn param_folded(params: &Map<String, Value>, key: &str) -> Option<String> {
    let value = match params.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let value = value.to_lowercase();
    if value.is_empty() { None } else { Some(value) }
}

/// v1 reads a param as `(cast(str, params.get(k)) or "").strip()` (`:330-334`):
/// absent, null and non-string all become the empty string, and the empty string
/// is "not filtered on". `None` here means "skip this filter".
fn param_text(params: &Map<String, Value>, key: &str) -> Option<String> {
    let value = match params.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let value = value.trim().to_string();
    if value.is_empty() { None } else { Some(value) }
}

/// v1 `_th_search_email` (`capability.py:517-518`) over `_run_imap` and
/// `imap_handler.search` (`:324-391`).
pub struct SearchEmail;

impl MailTool for SearchEmail {
    fn name(&self) -> &'static str {
        "search_email"
    }

    fn description(&self) -> &'static str {
        "Search emails in INBOX by sender, subject, keyword, date range, or triage category."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        30
    }

    /// Deliberately no `limit` key, and no `folder` either. v1's `search_email`
    /// card does offer `limit` (`capability.py:796`), and `imap_handler.py:52-53`
    /// is the ruling that it must not: a model-controlled limit is unbounded
    /// mailbox dumping, so the cap is the constant the seam already applies. The
    /// v2 card is the ruling, not the v1 card.
    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("sender", "Filter by sender address"),
            text("subject", "Filter by subject keyword"),
            text("keyword", "Full-text keyword search"),
            text("date_from", "ISO date lower bound (YYYY-MM-DD)"),
            text("date_to", "ISO date upper bound (YYYY-MM-DD)"),
            text(
                "triage",
                "Filter by triage category: actionable, informational, or noise",
            ),
            flag("unanswered", "Only unanswered emails"),
        ])
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let query = MailQuery::from_params(params);
        with_session(inner, |session| {
            session.search(query.criteria(), SEARCH_LIMIT)
        })
    }
}

// --- read_email -------------------------------------------------------------

/// v1 `_th_read_email` (`capability.py:520-521`) → `imap_handler.read_email`
/// (`:392-424`), whose whole body is the seam's `read`.
pub struct ReadEmail;

impl MailTool for ReadEmail {
    fn name(&self) -> &'static str {
        "read_email"
    }

    fn description(&self) -> &'static str {
        "Fetch the full plain-text body of an email by IMAP UID."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![text(DESC_UID, DESC_UID)])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let uid = uid_param(params);
        with_session(inner, |session| session.read(&uid, true))
    }
}

// --- download_attachments ---------------------------------------------------

/// v1 `_th_download_attachments` (`capability.py:523-524`) →
/// `imap_handler.download_attachments` (`:428-452`). v1 has no `dir` param; the
/// seam's `Option<&str>` exists so a caller can redirect the write, and v1's
/// caller passes nothing, so `None` it stays — the temp directory is chosen by
/// `imap_session::attachment_dir`, which is `new_tmp_path("email_{uid}_{hex}")`.
pub struct DownloadAttachments;

impl MailTool for DownloadAttachments {
    fn name(&self) -> &'static str {
        "download_attachments"
    }

    fn description(&self) -> &'static str {
        "Save all attachments of an email (by IMAP uid) to a temporary folder. Returns the absolute paths of the downloaded attachment files."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![text(DESC_UID, DESC_UID)])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let uid = uid_param(params);
        with_session(inner, |session| session.attachments(&uid, None))
    }
}

// --- draft_email ------------------------------------------------------------

/// v1 `_th_draft_email` (`capability.py:526-528`). Two things are not visible in
/// the schema and both are load-bearing: `from_addr` comes from the vault, never
/// from the caller, and the schema has no `attachments` key even though the
/// handler's params are passed straight to v1's `build_outgoing_message` — v1's
/// card at `capability.py:832-844` is the truth, and `imap_handler.py:458-464`
/// reads only `to`, `subject`, `body` and `in_reply_to`.
pub struct DraftEmail;

impl MailTool for DraftEmail {
    fn name(&self) -> &'static str {
        "draft_email"
    }

    fn description(&self) -> &'static str {
        "Create a draft email in the user's Drafts folder via IMAP."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        15
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("to", DESC_RECIPIENT),
            text("subject", DESC_SUBJECT),
            text("body", DESC_BODY),
            text("in_reply_to", DESC_IN_REPLY_TO),
        ])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["to", "subject", "body"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        // v1 casts the param through `str` and IMAPClient does the rest; an
        // absent recipient is v1's `None`/`""` and reaches the seam unchanged.
        let to = param_as_text(params, "to");
        let subject = param_as_text(params, "subject");
        let body = param_as_text(params, "body");
        with_session(inner, |session| session.draft(&to, &subject, &body))
    }
}

/// v1 `cast(str, params.get(k))` (`capability.py:529`, `:540`): present or absent,
/// the seam gets a string, and a JSON `null` reads as the empty string rather than
/// the literal `"null"` because v1's `cast` of `None` would be `"None"` — which no
/// server accepts either, so the empty string is the shape that can be tested.
fn param_as_text(params: &Map<String, Value>, key: &str) -> String {
    match params.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// The same coercion as [`param_as_text`], but reporting an empty result as `None`.
///
/// v1 writes `(cast(str, params.get(k)) or "")` and then tests truthiness before adding
/// the property (`caldav_handler.py:337-340`, `:349-359`), so an absent key, a null and an
/// empty string all mean the same thing to the ICS writer. Returning `Option` keeps that
/// merged at the seam instead of re-testing it in the implementor — but note this is
/// create-side only. On the *update* path v1 distinguishes absent from empty for
/// location/description/recurrence (`:422-436`), so those go through the map untouched.
fn text_or_none(params: &Map<String, Value>, key: &str) -> Option<String> {
    let text = param_as_text(params, key);
    if text.is_empty() { None } else { Some(text) }
}

// --- manage_email -----------------------------------------------------------

/// v1 `_th_manage_email` (`capability.py:531-532`) → `imap_handler.manage_email`
/// (`:529-569`). The four operations are `MailAction` types registered by
/// `imap_session::default_actions`, and the seam selects between them by v1's own
/// `operation` string — the registry is in the session layer, so no `match` here
/// duplicates it.
pub struct ManageEmail;

impl MailTool for ManageEmail {
    fn name(&self) -> &'static str {
        "manage_email"
    }

    fn description(&self) -> &'static str {
        "Manage an email: delete, mark as read, mark as important, or move to spam."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        15
    }

    fn properties(&self) -> Map<String, Value> {
        let mut operation = Map::new();
        operation.insert("type".to_string(), Value::String("string".to_string()));
        operation.insert(
            "enum".to_string(),
            Value::Array(
                ["delete", "mark_read", "mark_important", "move_to_spam"]
                    .into_iter()
                    .map(|value| Value::String(value.to_string()))
                    .collect(),
            ),
        );
        operation.insert(
            "description".to_string(),
            Value::String("The management operation to perform.".to_string()),
        );
        properties(vec![
            text(DESC_UID, DESC_UID),
            ("operation".to_string(), Value::Object(operation)),
        ])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid", "operation"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let uid = uid_param(params);
        let action = param_as_text(params, "operation");
        with_session(inner, |session| session.manage(&action, &uid, None))
    }
}

// ---------------------------------------------------------------------------
// The send trio — the three handlers that hold logic instead of delegating
// ---------------------------------------------------------------------------

/// v1's `SmtpCreds` (`imap_handler.py:38-45`), built by `_load_smtp_creds`
/// (`capability.py:453-462`). A value, not a vault read inside the transport,
/// because v1 reads it once per call and hands it down explicitly, and because the
/// missing-host case has to be reportable in v1's words.
#[derive(Clone, Debug)]
pub struct SmtpCredentials {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub from_addr: String,
    pub password: String,
}

/// v1 `imap_handler.send_email(creds=, params=)` (`imap_handler.py:474-528`).
///
/// Not [`MailTransport`]: the seam takes `(to, subject, body, cc)` and cannot carry
/// `in_reply_to`, `attachments` or the `SmtpCreds` v1 passes
/// (`capability.py:538-545`), and it has no impl yet. This is the call
/// `imap_handler.py` actually makes; the widened seam should bind to it at pass 10.
pub trait MailSender: Send + Sync {
    fn send(&self, creds: &SmtpCredentials, params: &Map<String, Value>) -> Value;
}

/// v1 `carddav_handler.monitor(client)`, opened by `_monitor_carddav`
/// (`capability.py:421-431`). Its own trait because neither [`ContactSource`] nor
/// [`ContactIndex`] refreshes anything: v1's monitor leg opens a CardDAV client from
/// the resolved provider and pulls the address book, while the seams describe the
/// address book as a store and not as a sync.
pub trait MailMonitor: Send + Sync {
    /// v1 passes the `{username}`-substituted URL, the address and the password
    /// (`:423-426`); the result is discarded, and an exception is logged and
    /// swallowed (`:430-431`).
    /// The leg behind v1's `_monitor_carddav` (`capability.py:421-431`): open, pull the
    /// address book, index it, let the result fall on the floor. v1 discards what `monitor`
    /// answers (`:429`) and swallows the exception (`:430-431`), so the seam returns
    /// [`Value::Null`] and no caller may depend on more than that.
    fn sync(&self, url: &str, username: &str, password: &str) -> Value;

    /// v1 `carddav_handler.open_client` (`carddav_handler.py:53-66`) **as the probe leg
    /// uses it** (`capability.py:198-211`): construct the client, send the principal
    /// PROPFIND, answer whether the credentials held. `Some(live)` is v1's
    /// `client is not None`, and that single test decides whether `"carddav"` reaches
    /// `active` (`:204`).
    ///
    /// A second method rather than [`MailMonitor::sync`] with its side effects shaved off,
    /// because the two v1 legs do different jobs: the monitor leg fetches the whole address
    /// book and writes it to the index; the probe leg fetches nothing and indexes nothing.
    /// Rerouting a probe through `sync` would put a monitor cycle's work on a path v1 runs
    /// at every reconnect, and would still hand back no verdict, because that door discards
    /// it (`carddav.rs:633-640`).
    ///
    /// **`None` means the door cannot answer — the honest state of every implementor this
    /// lane is allowed to see.** `CarddavContacts::open` does make v1's request
    /// (`carddav.rs:423-434` → `dav.rs:395-404`, a real PROPFIND), but `open` is an inherent
    /// method on a type this layer holds as `Arc<dyn MailMonitor>`, and the trait method it
    /// does expose throws the verdict away. So the default asks for nothing and the leg
    /// keeps the presence verdict it was already earning (v1's *weaker* outcome for
    /// CardDAV: divergence 1). Apply the one-method patch quoted in the module header
    /// (`Some(self.open(url, username, password))`) and the flag becomes a credential test
    /// with **no change in this file**: the caller, the wording and the refusal path are
    /// already wired to a door that answers, and
    /// `the_carddav_verdict_feeds_the_stored_row` proves it against a fake that does.
    fn probe(&self, _url: &str, _username: &str, _password: &str) -> Option<bool> {
        None
    }
}

/// v1's `item.get(key, "")` over the read result — `imap_session.rs:427` has the
/// same helper and it is private there.
fn field_text(item: &Value, key: &str) -> Value {
    item.get(key)
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()))
}

impl MailInner {
    /// v1 `_load_smtp_creds` (`capability.py:453-462`): the host is the gate, the
    /// port defaults to 587, TLS is the string `"1"`, and the address and password
    /// are cast, so an absent vault value is the empty string.
    fn smtp_creds(&self) -> Result<SmtpCredentials, Value> {
        let Some(host) = self.credential(KEY_SMTP_HOST) else {
            return Err(error(ERR_SMTP_UNCONFIGURED));
        };
        let port = self
            .credential(KEY_SMTP_PORT)
            .unwrap_or_else(|| "587".to_string())
            .parse::<u16>()
            .unwrap_or(587);
        Ok(SmtpCredentials {
            host,
            port,
            tls: self.credential(KEY_SMTP_TLS).as_deref() == Some("1"),
            from_addr: self.credential(KEY_EMAIL).unwrap_or_default(),
            password: self.credential(KEY_PASSWORD).unwrap_or_default(),
        })
    }

    /// v1 `params.get("attachments")` handed through untouched (`:573`, `:626`).
    fn attachments_param(params: &Map<String, Value>) -> Value {
        params.get("attachments").cloned().unwrap_or(Value::Null)
    }

    /// v1's `result["original"] = {...}` (`:575-584`, `:628-637`): only when
    /// `result.get("success")` is truthy, only these four keys, and `from` comes
    /// from the read's `from_addr`.
    fn stamp_original(result: &mut Value, original: &Value) {
        let success = result
            .get("success")
            .is_some_and(|value| !value.is_null() && value.as_bool() != Some(false));
        if !success {
            return;
        }
        let mut stamp = Map::new();
        for (key, source) in [
            ("from", "from_addr"),
            ("subject", "subject"),
            ("body", "body"),
            ("date", "date"),
        ] {
            stamp.insert(key.to_string(), field_text(original, source));
        }
        if let Some(object) = result.as_object_mut() {
            object.insert("original".to_string(), Value::Object(stamp));
        }
    }
}

/// v1 `_th_send_email` (`capability.py:538-546`).
pub struct SendEmail;

impl MailTool for SendEmail {
    fn name(&self) -> &'static str {
        "send_email"
    }

    fn description(&self) -> &'static str {
        "Send an email via SMTP."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn offered(&self, inner: &MailInner) -> bool {
        inner.credential(KEY_SMTP_HOST).is_some()
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("to", DESC_RECIPIENT),
            text("subject", DESC_SUBJECT),
            text("body", DESC_BODY),
            text("cc", DESC_CC),
            text("in_reply_to", DESC_IN_REPLY_TO),
            paths("attachments", DESC_ATTACHMENTS),
        ])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["to", "subject", "body"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        if !inner.protocols.imap() {
            return error(ERR_IMAP_NOT_CONNECTED);
        }
        let creds = match inner.smtp_creds() {
            Ok(creds) => creds,
            Err(refusal) => return refusal,
        };
        // v1 hands the whole param dict to the sender (`:543`), including keys the
        // card does not advertise, and the sender's success dict is returned as is.
        inner.seams.sender.send(&creds, params)
    }
}

/// v1 `_th_reply_email` (`capability.py:547-586`).
pub struct ReplyEmail;

impl MailTool for ReplyEmail {
    fn name(&self) -> &'static str {
        "reply_email"
    }

    fn description(&self) -> &'static str {
        "Reply to an email by UID. Reads the original email, then sends the reply. Returns the original email content."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn offered(&self, inner: &MailInner) -> bool {
        inner.credential(KEY_SMTP_HOST).is_some()
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            property("integer", "uid", "IMAP UID of the email to reply to"),
            text("body", "Plain-text reply body"),
            paths("attachments", DESC_ATTACHMENTS),
        ])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid", "body"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        if !inner.protocols.imap() {
            return error(ERR_IMAP_NOT_CONNECTED);
        }
        let uid = uid_param(params);
        if uid.is_empty() {
            return error(ERR_UID_REPLY);
        }
        let creds = match inner.smtp_creds() {
            Ok(creds) => creds,
            Err(refusal) => return refusal,
        };
        let original = with_session(inner, |session| session.read(&uid, true));
        // v1 tests membership (`:564`), not the message: a read that came back with
        // an error key is returned verbatim, error text and all.
        if original.get("error").is_some() {
            return original;
        }
        let mut outgoing = Map::new();
        outgoing.insert("to".to_string(), field_text(&original, "from_addr"));
        outgoing.insert(
            "subject".to_string(),
            Value::String(format!(
                "Re: {}",
                field_text(&original, "subject")
                    .as_str()
                    .unwrap_or_default()
            )),
        );
        outgoing.insert("body".to_string(), param(params, "body"));
        outgoing.insert(
            "in_reply_to".to_string(),
            field_text(&original, "message_id"),
        );
        outgoing.insert(
            "attachments".to_string(),
            MailInner::attachments_param(params),
        );
        let mut result = inner.seams.sender.send(&creds, &outgoing);
        MailInner::stamp_original(&mut result, &original);
        result
    }
}

/// v1 `params.get("body")` where the key may legitimately be absent (`:570`): the
/// sender sees what the caller sent, and an absent body is v1's `None`.
fn param(params: &Map<String, Value>, key: &str) -> Value {
    params.get(key).cloned().unwrap_or(Value::Null)
}

/// v1 `_th_forward_email` (`capability.py:588-637`).
pub struct ForwardEmail;

impl MailTool for ForwardEmail {
    fn name(&self) -> &'static str {
        "forward_email"
    }

    fn description(&self) -> &'static str {
        "Forward an email by UID to a new recipient. Reads the original email, then sends it. Returns the original content."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::Imap
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn offered(&self, inner: &MailInner) -> bool {
        inner.credential(KEY_SMTP_HOST).is_some()
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            property("integer", "uid", "IMAP UID of the email to forward"),
            text("to", DESC_RECIPIENT),
            paths("attachments", DESC_ATTACHMENTS),
        ])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid", "to"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        if !inner.protocols.imap() {
            return error(ERR_IMAP_NOT_CONNECTED);
        }
        let uid = uid_param(params);
        if uid.is_empty() {
            return error(ERR_UID_FORWARD);
        }
        // v1 strips `to` before testing it (`:594`), so whitespace is not a
        // recipient — unlike reply, which has no `to` param at all.
        let to = param_as_text(params, "to");
        if to.is_empty() {
            return error(ERR_TO_FORWARD);
        }
        let creds = match inner.smtp_creds() {
            Ok(creds) => creds,
            Err(refusal) => return refusal,
        };
        let original = with_session(inner, |session| session.read(&uid, true));
        if original.get("error").is_some() {
            return original;
        }
        let subject = field_text(&original, "subject")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let date = field_text(&original, "date")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let body = field_text(&original, "body")
            .as_str()
            .unwrap_or_default()
            .to_string();
        // v1's `from_name or from_addr` (`:609`).
        let from = match field_text(&original, "from_name").as_str() {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => field_text(&original, "from_addr")
                .as_str()
                .unwrap_or_default()
                .to_string(),
        };
        let forwarded = format!(
            "---------- Forwarded message ----------\nFrom: {from}\nDate: {date}\nSubject: {subject}\n\n{body}"
        );
        let mut outgoing = Map::new();
        outgoing.insert("to".to_string(), Value::String(to));
        outgoing.insert(
            "subject".to_string(),
            Value::String(format!("Fwd: {subject}")),
        );
        outgoing.insert("body".to_string(), Value::String(forwarded));
        outgoing.insert(
            "attachments".to_string(),
            MailInner::attachments_param(params),
        );
        let mut result = inner.seams.sender.send(&creds, &outgoing);
        MailInner::stamp_original(&mut result, &original);
        result
    }
}

// ---------------------------------------------------------------------------
// The CalDAV and CardDAV halves of the card list
// ---------------------------------------------------------------------------

/// Seconds in a day — the constant `imap_session.rs:351` uses for v1's window.
const SECONDS_PER_DAY: i64 = 86_400;

/// v1's `datetime` bound rendered for the seam: an ISO instant in UTC. A bound the
/// caller gave is passed through verbatim instead (see [`window_of`]).
fn moment(offset: i64) -> String {
    Timestamp::from_second(offset)
        .map(|instant| format!("{}", instant.strftime("%Y-%m-%dT%H:%M:%SZ")))
        .unwrap_or_default()
}

/// v1 `_run_caldav` (`capability.py:643-654`) over the [`CalendarStore`] seam.
///
/// The seam has no open step — its methods answer directly — so v1's
/// `Failed to open CalDAV connection.` arm (`:650-651`, `ERR_CALDAV_OPEN_FAILED`)
/// belongs to whatever implements the seam and reaches this layer as that impl's own
/// `{"error": …}`. The constant stays exported so that impl can use the same words.
fn with_calendar(inner: &MailInner, run: impl FnOnce(&dyn CalendarStore) -> Value) -> Value {
    if !inner.protocols.caldav() {
        return error(ERR_CALDAV_NOT_CONNECTED);
    }
    run(inner.seams.calendar.as_ref())
}

/// The window v1 lists when the caller gives no bounds: now to now+7 days
/// (`caldav_handler.py`, `_LIST_DEFAULT_FUTURE_DAYS`), not the 30-day ingest window
/// (`_DEFAULT_PAST_DAYS`), which belongs to `sync_events` and not to this tool.
/// Given bounds are v1's verbatim strings (`:470-477`).
fn window_of(params: &Map<String, Value>) -> (String, String) {
    let now = utc_now().as_second();
    let start = param_as_text(params, "date_from");
    let end = param_as_text(params, "date_to");
    (
        if start.is_empty() { moment(now) } else { start },
        if end.is_empty() {
            moment(now + (EVENT_DEFAULT_FUTURE_DAYS as i64) * SECONDS_PER_DAY)
        } else {
            end
        },
    )
}

/// v1's `_LIST_DEFAULT_LIMIT` / `_LIST_MAX_LIMIT` (`caldav_handler.py:110-111`), which
/// is what the card's "1-200, default 50" describes.
fn event_limit(params: &Map<String, Value>) -> usize {
    match params.get("limit").and_then(Value::as_u64) {
        None => EVENT_DEFAULT_LIMIT,
        Some(value) => {
            let value = usize::try_from(value).unwrap_or(EVENT_DEFAULT_LIMIT);
            if value == 0 {
                EVENT_DEFAULT_LIMIT
            } else {
                value.min(EVENT_MAX_LIMIT)
            }
        }
    }
}

/// v1 `list_events` (`capability.py:665-666`) → `caldav_handler.list_events`
/// (`:455-529`): window, soonest first, then the head slice.
pub struct ListEvents;

impl MailTool for ListEvents {
    fn name(&self) -> &'static str {
        "list_events"
    }

    fn description(&self) -> &'static str {
        "List calendar events from the live CalDAV server in a window (default: now to +7 days), soonest first."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CalDav
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("date_from", "Window start (ISO date or datetime)"),
            text("date_to", "Window end (ISO date or datetime)"),
            number("limit", "Max events to return (1-200, default 50)"),
        ])
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let (start, end) = window_of(params);
        let limit = event_limit(params);
        with_calendar(inner, |calendar| {
            let mut found = calendar.list(&start, &end);
            // A head slice is right here for the reason it is wrong for mail: the
            // rows are soonest first, so what falls off the end is the far future.
            let mut rows = found
                .get("events")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            rows.sort_by_key(start_key);
            rows.truncate(limit);
            let count = i64::try_from(rows.len()).unwrap_or(i64::MAX);
            if let Some(object) = found.as_object_mut() {
                object.insert("events".to_string(), Value::Array(rows));
                object.insert("count".to_string(), Value::from(count));
            }
            found
        })
    }
}

/// v1's sort key (`caldav_handler.py`, the event's start), owned so the comparison
/// cannot borrow out of the row, and empty sorts first as v1's `or ""` does.
fn start_key(row: &Value) -> String {
    row.get("start")
        .or_else(|| row.get("dtstart"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// v1 `_DESC_CALDAV_UID` (`capability.py:37`).
const DESC_CALDAV_UID: &str = "CalDAV event UID";

/// v1 `_DESC_CALDAV_RRULE` (`capability.py:38-42`).
const DESC_CALDAV_RRULE: &str = "Optional RFC-5545 recurrence rule (RRULE) for a repeating event, e.g. 'FREQ=DAILY', 'FREQ=WEEKLY;BYDAY=MO,WE,FR', 'FREQ=MONTHLY'. Omit for a one-off event.";

/// v1 `get_event` (`capability.py:668-669`) → `caldav_handler.get_event`
/// (`:531-578`): UID first, then a unique title substring.
pub struct GetEvent;

impl MailTool for GetEvent {
    fn name(&self) -> &'static str {
        "get_event"
    }

    fn description(&self) -> &'static str {
        "Fetch one calendar event from the live CalDAV server by UID, or by title (unique substring match)."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CalDav
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("uid", DESC_CALDAV_UID),
            text("title", "Event title to match when uid is unknown"),
        ])
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let uid = param_as_text(params, "uid");
        let title = param_as_text(params, "title");
        // Both travel as the caller wrote them, because v1 hands the whole params dict
        // to `caldav_handler.get_event` (`capability.py:669`) and the branch lives there
        // (`:524-540`): a non-empty `uid` searches by UID, else a non-empty `title` does
        // the unique substring match, else the error. `CalendarStore::get` was widened to
        // carry both (`ports.rs:452-459`) while this lane was open, so the precedence is
        // the seam's again, which is where v1 keeps it.
        with_calendar(inner, |calendar| calendar.get(&uid, &title))
    }
}

/// v1 `create_event` (`capability.py:656-657`) → `caldav_handler.create_event`.
pub struct CreateEvent;

impl MailTool for CreateEvent {
    fn name(&self) -> &'static str {
        "create_event"
    }

    fn description(&self) -> &'static str {
        "Create a new calendar event on the CalDAV server."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CalDav
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("summary", "Event title"),
            text("dtstart", "Start (ISO 8601 UTC)"),
            text("dtend", "End (ISO 8601 UTC)"),
            text("location", "Optional location"),
            text("description", "Optional description"),
            text("calendar_name", "Target calendar name"),
            text("recurrence", DESC_CALDAV_RRULE),
        ])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["summary", "dtstart", "dtend"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        // v1 `create_event` reads seven params (`caldav_handler.py:312-317`, `:337-340`)
        // and the tool card advertises all of them (`:2286-2289` above), so all seven are
        // handed on. Dropping `location`, `calendar` and `recurrence` here was a silent
        // betrayal of the schema: the model was told it could repeat an event in a named
        // calendar and got a one-off in whatever the server listed first.
        let event = EventDraft {
            summary: param_as_text(params, "summary"),
            start: param_as_text(params, "dtstart"),
            end: param_as_text(params, "dtend"),
            note: text_or_none(params, "description"),
            location: text_or_none(params, "location"),
            calendar: text_or_none(params, "calendar_name"),
            recurrence: text_or_none(params, "recurrence"),
        };
        with_calendar(inner, move |calendar| calendar.create(&event))
    }
}

/// v1 `update_event` (`capability.py:659-660`) → `caldav_handler.update_event`.
pub struct UpdateEvent;

impl MailTool for UpdateEvent {
    fn name(&self) -> &'static str {
        "update_event"
    }

    fn description(&self) -> &'static str {
        "Update an existing calendar event by UID."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CalDav
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("uid", DESC_CALDAV_UID),
            text("summary", "New title"),
            text("dtstart", "New start (ISO 8601 UTC)"),
            text("dtend", "New end (ISO 8601 UTC)"),
            text("location", "New location"),
            text("description", "New description"),
            text("recurrence", DESC_CALDAV_RRULE),
        ])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let uid = param_as_text(params, "uid");
        // v1 builds its update dict from the params that are present: an absent key
        // is not a blanking, so `None` never reaches the store as "".
        let mut updates = Map::new();
        for key in [
            "summary",
            "dtstart",
            "dtend",
            "location",
            "description",
            "recurrence",
        ] {
            if let Some(value) = params.get(key) {
                updates.insert(key.to_string(), value.clone());
            }
        }
        with_calendar(inner, |calendar| calendar.update(&uid, &updates))
    }
}

/// v1 `delete_event` (`capability.py:662-663`).
pub struct DeleteEvent;

impl MailTool for DeleteEvent {
    fn name(&self) -> &'static str {
        "delete_event"
    }

    fn description(&self) -> &'static str {
        "Delete a calendar event from the CalDAV server by UID."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CalDav
    }

    fn seconds(&self) -> u64 {
        30
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![text("uid", "CalDAV event UID to delete")])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        let uid = param_as_text(params, "uid");
        with_calendar(inner, |calendar| calendar.delete(&uid))
    }
}

/// v1 `find_free_slots` (`capability.py:671-674`): the flag only — the one CalDAV
/// tool whose v1 handler never opens a client, so `_run_caldav` is not in its path.
pub struct FindFreeSlots;

impl MailTool for FindFreeSlots {
    fn name(&self) -> &'static str {
        "find_free_slots"
    }

    fn description(&self) -> &'static str {
        "Find free time slots within working hours."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CalDav
    }

    fn seconds(&self) -> u64 {
        15
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("date_from", "Window start (ISO 8601)"),
            text("date_to", "Window end (ISO 8601)"),
            number(
                "min_duration_minutes",
                "Minimum slot length in minutes (default 30)",
            ),
            number(
                "working_hours_start",
                "Working day start hour 0-23 (default 8)",
            ),
            number(
                "working_hours_end",
                "Working day end hour 0-23 (default 18)",
            ),
        ])
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        if !inner.protocols.caldav() {
            return error(ERR_CALDAV_NOT_CONNECTED);
        }
        let start = param_as_text(params, "date_from");
        let end = param_as_text(params, "date_to");
        inner.seams.calendar.free_slots(&start, &end)
    }
}

/// v1 `get_attendees` (`capability.py:676-679`), which likewise skips the client.
pub struct GetAttendees;

impl MailTool for GetAttendees {
    fn name(&self) -> &'static str {
        "get_attendees"
    }

    fn description(&self) -> &'static str {
        "Return resolved attendee details for a calendar event."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CalDav
    }

    fn seconds(&self) -> u64 {
        15
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![text("uid", DESC_CALDAV_UID)])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["uid"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        if !inner.protocols.caldav() {
            return error(ERR_CALDAV_NOT_CONNECTED);
        }
        let uid = param_as_text(params, "uid");
        inner.seams.calendar.attendees(&uid)
    }
}

/// v1 `_th_list_contacts` (`capability.py:685-686`) → `carddav_handler.list_contacts`
/// (`:240-290`), whose limit is a clamp: default 20, max 50.
pub struct ListContacts;

impl MailTool for ListContacts {
    fn name(&self) -> &'static str {
        "list_contacts"
    }

    fn description(&self) -> &'static str {
        "List contacts from the knowledge store, optionally filtered by query."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CardDav
    }

    fn seconds(&self) -> u64 {
        15
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![
            text("query", "Free-text search term"),
            number("limit", "Max results (default 20, max 50)"),
        ])
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        if !inner.protocols.carddav() {
            return error(ERR_CARDDAV_NOT_CONNECTED);
        }
        let limit = match params.get("limit").and_then(Value::as_u64) {
            None => CONTACT_DEFAULT_LIMIT,
            Some(value) => {
                let value = usize::try_from(value).unwrap_or(CONTACT_DEFAULT_LIMIT);
                if value == 0 {
                    CONTACT_DEFAULT_LIMIT
                } else {
                    value.min(CONTACT_MAX_LIMIT)
                }
            }
        };
        let found = inner.seams.contacts.list(query_param(params));
        cap_contacts(found, limit)
    }
}

/// v1's `params.get("query")` (`carddav_handler.py:245`): a blank is `None`, and the
/// store lists everything.
fn query_param(params: &Map<String, Value>) -> Option<&str> {
    match params.get("query") {
        Some(Value::String(value)) if !value.trim().is_empty() => Some(value.trim()),
        _ => None,
    }
}

/// v1's `[:limit]` over the rows, with the `count` that goes with them. A head slice
/// is right here for the reason it is wrong for mail: the store returns the
/// most-recently-seen first, so the tail is the stale end.
fn cap_contacts(found: Value, limit: usize) -> Value {
    let mut found = match found {
        Value::Object(map) => map,
        scalar => return scalar,
    };
    let rows = match found.remove("contacts") {
        Some(Value::Array(rows)) => rows,
        _ => Vec::new(),
    };
    let kept: Vec<Value> = rows.into_iter().take(limit).collect();
    let count = i64::try_from(kept.len()).unwrap_or(i64::MAX);
    found.insert("contacts".to_string(), Value::Array(kept));
    found.insert("count".to_string(), Value::from(count));
    Value::Object(found)
}

/// v1 `_th_get_contact` (`capability.py:690-691`) → `carddav_handler.get_contact`.
pub struct GetContact;

impl MailTool for GetContact {
    fn name(&self) -> &'static str {
        "get_contact"
    }

    fn description(&self) -> &'static str {
        "Look up a single contact by email address or display name."
    }

    fn group(&self) -> ToolGroup {
        ToolGroup::CardDav
    }

    fn seconds(&self) -> u64 {
        15
    }

    fn properties(&self) -> Map<String, Value> {
        properties(vec![text(
            "identifier",
            "Email address or display name to look up",
        )])
    }

    fn required(&self) -> Vec<&'static str> {
        vec!["identifier"]
    }

    fn handle(&self, inner: &MailInner, params: &Map<String, Value>) -> Value {
        if !inner.protocols.carddav() {
            return error(ERR_CARDDAV_NOT_CONNECTED);
        }
        let identifier = param_as_text(params, "identifier");
        inner.seams.contacts.get(&identifier)
    }
}

// ---------------------------------------------------------------------------
// The registry
// ---------------------------------------------------------------------------

/// Every tool the capability can declare, in v1's emission order:
/// `_build_imap_tools` starts with `_build_smtp_tools` (`capability.py:775`) and
/// then adds its own five, then `_build_caldav_tools`' seven, then
/// `_build_carddav_tools`' two. `get_tools` filters this one list by the flags
/// instead of rebuilding it per protocol, which is what keeps a connected mailbox's
/// card order identical to v1's without a second table to keep in step.
#[must_use]
pub fn tools() -> Vec<Arc<dyn MailTool>> {
    vec![
        Arc::new(SendEmail),
        Arc::new(ReplyEmail),
        Arc::new(ForwardEmail),
        Arc::new(SearchEmail),
        Arc::new(ReadEmail),
        Arc::new(DownloadAttachments),
        Arc::new(DraftEmail),
        Arc::new(ManageEmail),
        Arc::new(ListEvents),
        Arc::new(GetEvent),
        Arc::new(CreateEvent),
        Arc::new(UpdateEvent),
        Arc::new(DeleteEvent),
        Arc::new(FindFreeSlots),
        Arc::new(GetAttendees),
        Arc::new(ListContacts),
        Arc::new(GetContact),
    ]
}
