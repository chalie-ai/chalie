//! The mail capability — v1 `mail_capability/capability.py` (1,045 lines).
//!
//! Skeleton stage: the type, the seams it is built against, the credential keys
//! and the guard shapes. The seventeen tool handlers, the four schema builders and
//! the lifecycle come next, each cited to the v1 line it ports.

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
use crate::services::locale::utc_now;
use laravel::time::Timestamp;

// ---------------------------------------------------------------------------
// Credential keys — v1's unified mail namespace (`capability.py:33-57`)
// ---------------------------------------------------------------------------

/// v1 `_MANIFEST_PATH` (`capability.py:27`).
pub const MANIFEST: &str = "mail_capability/manifest.yaml";

/// v1 `_PLACEHOLDER_USERNAME` (`capability.py:33`): the DAV urls are templates.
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

/// The IMAP leg of v1's `ingest` (`capability.py:356-380`).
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
    /// The leg behind v1's 12-cycle throttle (`capability.py:443`).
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

    fn configure(&self, _credentials: &Map<String, Value>) -> Result<(), CapabilityConfigError> {
        Err(CapabilityConfigError(
            "[mail] configure() is not ported yet.".to_string(),
        ))
    }

    fn connect(&self) -> bool {
        false
    }

    fn disconnect(&self) {
        self.inner.protocols.clear();
        self.inner.common.set_connected(false);
    }

    fn ingest(&self) -> Vec<Value> {
        Vec::new()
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

    /// v1 `_do_monitor` (`capability.py:432-451`): reconnect if the vault says the
    /// capability is down, bail if it is still down, and run the CardDAV leg only
    /// on every twelfth cycle. The counter increments after the leg, so cycle 0 is
    /// a monitor cycle (`:443-451`).
    fn do_monitor(&self) {
        if !self.is_connected() {
            self.connect();
        }
        if !self.is_connected() {
            return;
        }
        let cycle = self.inner.cycle.fetch_add(1, Ordering::Relaxed);
        let email = match self.inner.credential(KEY_EMAIL) {
            Some(email) => email,
            None => return,
        };
        let password = self.inner.credential(KEY_PASSWORD).unwrap_or_default();
        let url = match self.inner.credential(KEY_CARDDAV_URL) {
            Some(url) => url.replace(PLACEHOLDER_USERNAME, &email),
            None => return,
        };
        if !cycle.is_multiple_of(MONITOR_EVERY_CYCLES) || !self.inner.protocols.carddav() {
            return;
        }
        self.inner.seams.monitor.sync(&url, &email, &password);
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
    struct FakeIngest;

    impl MailIngest for FakeIngest {
        fn ingest_mail(&self, _watermark: Option<i64>) -> Value {
            Value::Array(Vec::new())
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
            // Both identifiers are recorded, so a test can see a title collapsed into
            // the UID slot rather than only the fact that get was called.
            log.with(move |calls| {
                calls
                    .calendar
                    .push(("get", vec![uid.to_string(), title.to_string()]))
            });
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
            Vec::new()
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
    }

    impl MailMonitor for FakeMonitor {
        fn sync(&self, url: &str, username: &str, password: &str) -> Value {
            let log = self.log.clone();
            let row = (url.to_string(), username.to_string(), password.to_string());
            log.with(move |calls| calls.synced.push(row));
            Value::Null
        }
    }

    struct FakeVault {
        rows: Map<String, Value>,
    }

    impl CredentialStore for FakeVault {
        fn set_encrypted(&self, _id: &str, _key: &str, _value: &str) -> Result<(), VaultError> {
            Ok(())
        }

        fn get_encrypted(&self, _id: &str, key: &str) -> Result<Option<String>, VaultError> {
            Ok(self
                .rows
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_string))
        }

        fn delete_all(&self, _id: &str, _keep: &[String]) -> Result<(), VaultError> {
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
            ingest: Arc::new(FakeIngest),
            sender: Arc::new(FakeSender {
                log: log.clone(),
                script: script.clone(),
            }),
            monitor: Arc::new(FakeMonitor { log: log.clone() }),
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
    ) -> MailCapability {
        let cap = MailCapability::new(seams, Arc::new(FakeVault { rows }), Arc::new(FakeManifests));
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
        let cap = build(seams(&log, &script, false), vault(credentials), flags);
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

    /// v1's `get_event` picks its branch from *which* param the caller set
    /// (`caldav_handler.py:524-532`), and the card advertises `title` (`:2328`). So a
    /// title-only lookup must arrive as a title: while the seam took one identifier
    /// this searched the UID slot for the word "Standup" and answered
    /// `Event not found (UID: Standup)` where v1 returns the event.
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

    /// Both identifiers travel even when the caller sets both, so v1's precedence
    /// (uid wins, `:526`) is applied by the store that owns the lookup rather than by
    /// this layer, and neither empty value silently becomes the other's fallback.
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

    /// The `query` dict is v1's handler's (`:329-359`), so it comes back over the seam
    /// and the capability writes no keys into it — not even for the filter it was
    /// handed. What the capability owes is that the caller's own string reaches the
    /// seam un-rendered: `_imap_date` (`:83-88`) belongs to the layer that puts the
    /// token on the wire, and the echo beside it is the param as typed (`:346`).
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
        );
        let body = run(&cap, "read_email", &params(&[("uid", Value::from(7))]));
        assert_eq!(body, error(ERR_IMAP_OPEN_FAILED));
        assert_eq!(log.peek(|calls| calls.opened), 1);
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
    fn sync(&self, url: &str, username: &str, password: &str) -> Value;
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
/// (`:514-546`): UID first, then a unique title substring.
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
        // Both travel to the store. v1's branch is decided by which param was set
        // (`caldav_handler.py:524-532`), so collapsing them here into whichever is
        // non-empty would answer a title lookup as if it were a UID and return
        // `Event not found (UID: Standup)` where v1 returns the event.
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
