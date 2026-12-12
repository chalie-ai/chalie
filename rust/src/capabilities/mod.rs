//! The capability layer — v1 `backend/capabilities/` (24 files, 5,419 lines at
//! tip `8e038a95`).
//!
//! v1's `capabilities/base.py` (232 lines) is the ABC with nine abstract methods
//! and the credential/connection machinery. Pass 16 wave 1 already owns that: it
//! is `agent::capability::AbstractCapability` (`agent/capability.rs:282-377`) plus
//! `ConnectionState` (:226), `ManifestCache` (:240), `ManifestSource` (:255),
//! `CredentialStore` (:262) and `CapabilityConfigError` (:272). This module does
//! not re-declare it. It supplies what wave 1 left unimplemented — the base
//! *struct* every package embeds ([`base::CapabilityCommon`]), the seams each
//! package's external I/O sits behind ([`ports`]), and the six packages.
//!
//! The dispatch half of the same ABC — `CAPABILITY_KEY`, `ACTION_HANDLERS`,
//! `_dispatch`, the unknown-action ladder — is `agent::capability::CapabilityAbility`
//! (`agent/capability.rs:85`), and every capability here implements it, which is
//! what makes a capability callable as an `Ability` from the step loop.

mod base;
// The container is crate-internal: `app.rs` boots it, and a route reaches it through
// `boot::registry()`, never as part of this module's public surface.
pub(crate) mod boot;
mod contact_resolver;
mod home;
mod imessage;
// `mail` stays a named module rather than a wall of re-exports: the DAV wire in
// `mail::dav` is a layer the handlers and the store both reach through it, and none of it
// has a caller until the capability lands, so it must stay visible to be alive.
pub mod mail;
mod ports;
mod telegram;
mod ubiquiti;

pub use base::{CapabilityCommon, NOT_CONNECTED};
pub use contact_resolver::{
    CONTACT_KEY_PREFIX, ContactIndex, ContactRow, index_contact_profile, index_person,
    parse_contact_row, resolve as resolve_contact,
};
pub use home::{
    EVENT_STATE_CHANGED, HomeCapability, HomeRest, HomeStateBridge, KEY_TOKEN, KEY_URL,
    KEY_VERIFY_SSL,
};
pub use imessage::{
    APPLE_ONLY, ImessageCapability, KEY_HANDLE, NOT_PERMITTED, RESULT_TAG, SEND_TIMEOUT_SECONDS,
};
pub use mail::{
    ACTIONABLE, AnchorTriage, Attribute, Component, CustomMail, Email, EventError, INFORMATIONAL,
    LineError, NOISE, Node, Property, ServerSettings, Stream, TYPE_OTHER, UnifiedProvider, VCard,
    VEvent, XmlError, discover_provider, email_text, list_supported_providers, parse_event,
    parse_vcard, read_calendar_stream, read_document, read_one, read_stream,
};
pub use ports::{
    AppleScript, CalendarStore, ContactSource, EmailTriage, HomeEvents, HttpFetch, HttpReply,
    HttpRequest, ImapMail, Method, NoCode, PromptedCode, TelegramApi, TransportError,
    TransportKind,
};
pub use telegram::{DEFAULT_TIMEOUT, MESSAGE_KINDS, TelegramCapability, WEBHOOK_SET};
// The UniFi keys share names with home's (`ubiquiti:url` beside `home:url`), so only
// the type crosses this boundary; callers reach the keys through `ubiquiti::*`.
pub use ubiquiti::UbiquitiCapability;

use std::path::PathBuf;
use std::sync::Arc;

use self::mail::{MailCapability, MailSeams};

use crate::agent::capability::{
    AbstractCapability, CapabilitySource, CredentialStore, ManifestSource,
};

/// One entry of v1's discovery loop: the package directory plus the class the
/// manifest's `entry_class` names (`__init__.py:41,44-47`). Rust has no
/// `importlib`, so the packages are wired here and everything else — the id
/// taken from the manifest, the skip rules, the failure isolation — is ported.
pub struct Wired {
    /// v1 `subdir.name`, also the fallback id at `__init__.py:35`.
    pub package: &'static str,
    /// v1 `getattr(module, entry_class_name)()` at `__init__.py:46-47`. Rust has no
    /// `importlib`, so a package's seams are captured in this factory instead of
    /// being injected through an import — hence a boxed factory, not a plain `fn()`.
    pub build: WiredBuilder,
    /// v1 `manifest.get("id", subdir.name)` at `__init__.py:40` when the
    /// manifest is unreadable; the registry still prefers the manifest's own id.
    pub id: &'static str,
}

pub type WiredBuilder = Arc<dyn Fn() -> Arc<dyn AbstractCapability> + Send + Sync>;

/// The seams the wired packages are built against. Each package takes only the
/// fields it uses. Mail is the exception and the reason it is a bundle: its eight
/// collaborators are only constructible together, so they arrive as one
/// `Option<MailSeams>` on [`Seams::mail`] rather than as eight optional fields.
/// Every field is optional, and that is the whole design.
///
/// v1 does not ask whether a package's dependencies exist: it imports the module, and an
/// `ImportError` (or anything else the constructor raises) is caught per package and the
/// package is simply not in the registry (`__init__.py:57-64`). An absent seam here is the
/// compile-time equivalent — the I/O behind it has no production implementor yet — so the
/// package is left out rather than built against a fake that would answer successfully with
/// nothing behind it. Registering a capability whose every call silently returns an empty
/// list is the one failure mode worse than not registering it: v1's UI shows
/// `is_connected()` false, and a stub would show it true.
pub struct Seams {
    pub http: Option<Arc<dyn HttpFetch>>,
    pub credentials: Option<Arc<dyn CredentialStore>>,
    pub manifests: Option<Arc<dyn ManifestSource>>,
    pub home_events: Option<Arc<dyn HomeEvents>>,
    pub home_bridge: Option<Arc<dyn HomeStateBridge>>,
    pub apple_script: Option<Arc<dyn AppleScript>>,
    pub telegram_api: Option<Arc<dyn TelegramApi>>,
    /// The 2FA ask a UniFi sign-in blocks on; `NoCode` until the messaging layer is
    /// reachable from the capability registry.
    pub code: Option<Arc<dyn PromptedCode>>,
    /// The mail package's eight collaborators, as one bundle rather than eight optional
    /// fields, because they are only constructible together: `VaultImap::new` takes the
    /// triage and outgoing-message seams (`mail/connect.rs:105-110`) and
    /// `CarddavContacts::new` takes the contact index (`mail/carddav.rs:412`), so no subset
    /// of the bundle can be built to stand on its own.
    ///
    /// `None` for a specific reason, which is now worth naming: every mail seam has a
    /// production implementor — `VaultImap`, `ImapHandler`, `LettreMail`, `CarddavContacts`,
    /// `Caldav`, `AnchorTriage`, `ContactService`, `ImapConnection` — so the mail lane's own
    /// work is done. What is missing is one adapter *underneath* them:
    /// `AnchorTriage::new` needs an `Embedder` (`mail/triage.rs:100`), and the only two
    /// implementors of that trait are the test fakes in the same file (`:168`, `:189`). The
    /// trait's own doc puts it in the providers pass alongside `ModelRunner`
    /// (`tools/search/router.rs:36-41`), not in the mail pass. Mail is one adapter from
    /// registering, and that adapter is not mail's to write.
    pub mail: Option<MailSeams>,
}

/// The package directories discovery knows about — the five `*_capability` directories
/// committed at `<repo>/backend/capabilities`, which is what v1's
/// `sorted(capabilities_dir.iterdir())` yields on a stock install (`__init__.py:27`).
///
/// Spelled out instead of read from disk, because v2's binary cannot import what it was not
/// compiled with (`agent-style-forks.md`), so the walk is a compile-time list. Its only job
/// is to make the gap between "on disk" and "wired" reportable: see [`boot`].
pub const PACKAGES: [&str; 5] = [
    "home_capability",
    "imessage_capability",
    "mail_capability",
    "telegram_capability",
    "ubiquiti_capability",
];

/// The wired packages, in the order v1's `sorted(capabilities_dir.iterdir())`
/// yields them (`__init__.py:27`). `mail` joins as its stages land.
pub fn wired_packages(seams: &Seams) -> Vec<Wired> {
    let mut wired = Vec::new();

    // Each block is v1's per-package `try:` in miniature: without its seams the package is
    // not constructed, and nothing here can panic on the way.
    if let (Some(http), Some(events), Some(bridge), Some(credentials), Some(manifests)) = (
        seams.http.clone(),
        seams.home_events.clone(),
        seams.home_bridge.clone(),
        seams.credentials.clone(),
        seams.manifests.clone(),
    ) {
        wired.push(Wired {
            package: "home_capability",
            id: "home",
            build: Arc::new(move || {
                Arc::new(HomeCapability::new(
                    Arc::clone(&http),
                    Arc::clone(&events),
                    Arc::clone(&bridge),
                    Arc::clone(&credentials),
                    Arc::clone(&manifests),
                ))
            }),
        });
    }

    if let (Some(script), Some(credentials), Some(manifests)) = (
        seams.apple_script.clone(),
        seams.credentials.clone(),
        seams.manifests.clone(),
    ) {
        wired.push(Wired {
            package: "imessage_capability",
            id: "imessage",
            build: Arc::new(move || {
                Arc::new(ImessageCapability::new(
                    Arc::clone(&script),
                    Arc::clone(&credentials),
                    Arc::clone(&manifests),
                ))
            }),
        });
    }

    // Alphabetically between `imessage_capability` and `telegram_capability`, which is
    // where v1's `sorted(capabilities_dir.iterdir())` puts `mail_capability`.
    if let (Some(mail), Some(credentials), Some(manifests)) = (
        seams.mail.clone(),
        seams.credentials.clone(),
        seams.manifests.clone(),
    ) {
        wired.push(Wired {
            package: "mail_capability",
            id: "mail",
            build: Arc::new(move || {
                Arc::new(MailCapability::new(
                    mail.clone(),
                    Arc::clone(&credentials),
                    Arc::clone(&manifests),
                ))
            }),
        });
    }

    if let (Some(api), Some(credentials), Some(manifests)) = (
        seams.telegram_api.clone(),
        seams.credentials.clone(),
        seams.manifests.clone(),
    ) {
        wired.push(Wired {
            package: "telegram_capability",
            id: "telegram",
            build: Arc::new(move || {
                Arc::new(TelegramCapability::new(
                    Arc::clone(&api),
                    Arc::clone(&credentials),
                    Arc::clone(&manifests),
                ))
            }),
        });
    }

    if let (Some(http), Some(code), Some(credentials), Some(manifests)) = (
        seams.http.clone(),
        seams.code.clone(),
        seams.credentials.clone(),
        seams.manifests.clone(),
    ) {
        wired.push(Wired {
            package: "ubiquiti_capability",
            id: "ubiquiti",
            build: Arc::new(move || {
                Arc::new(UbiquitiCapability::new(
                    Arc::clone(&http),
                    Arc::clone(&code),
                    Arc::clone(&credentials),
                    Arc::clone(&manifests),
                ))
            }),
        });
    }

    wired
}
/// v1 `_capabilities_cache` + `load_capabilities()` (`__init__.py:14-72`): the
/// instances live for the process lifetime so in-memory state such as
/// `_connected` survives across API calls (`__init__.py:14-15`).
///
/// v1 keys by the manifest id; so does this. The one behavioural difference is
/// recorded in `rust/plan/agent-style-forks.md`: discovery cannot import an
/// arbitrary class from a directory, so a package that is on disk but not wired
/// here is absent from the registry rather than loaded.
///
/// Precisely absent, not skipped: [`CapabilityRegistry::skipped`] is only ever
/// populated by the missing-manifest rule (`__init__.py:32-33`), because v1's own
/// skipped list comes from walking the directory, which this port never does. A
/// package dropped for want of a seam therefore vanishes silently at this layer, and
/// the caller that knows why has to report it — which is what `services`' boot
/// container does, mirroring v1's `logger.error("Failed to load capability '%s' ...")`
/// (`__init__.py:58-64`).
#[derive(Default)]
pub struct CapabilityRegistry {
    entries: Vec<(String, Arc<dyn AbstractCapability>)>,
    skipped: Vec<String>,
}

impl CapabilityRegistry {
    /// v1 `load_capabilities()` body: skip anything that is not a package or is
    /// underscore-prefixed (`__init__.py:28-29`), skip a package with no
    /// manifest (`:32-33`), keep going when a package raises (`:57-64`).
    pub fn load(manifests: &dyn ManifestReader, mut wired: Vec<Wired>) -> Self {
        let mut registry = Self::default();
        wired.sort_by(|left, right| left.package.cmp(right.package));
        for entry in wired {
            let manifest_path = manifests.capability_path(entry.package);
            if !manifests.exists(&manifest_path) {
                registry.skipped.push(entry.package.to_string());
                continue;
            }
            let id = manifests
                .read(&manifest_path)
                .ok()
                .and_then(|manifest| {
                    manifest
                        .get("id")
                        .and_then(|value| value.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| entry.id.to_string());
            registry.entries.push((id, (entry.build)()));
        }
        laravel::report(laravel::Error::msg(format!(
            "Capability discovery complete: {} capability(ies) loaded — {}",
            registry.entries.len(),
            if registry.entries.is_empty() {
                "none".to_string()
            } else {
                registry
                    .entries
                    .iter()
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        )));
        registry
    }

    pub fn skipped(&self) -> &[String] {
        &self.skipped
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn AbstractCapability>> {
        self.entries
            .iter()
            .find(|(entry_id, _)| entry_id == id)
            .map(|(_, cap)| Arc::clone(cap))
    }

    /// The registry in discovery order, keyed by the id v1 used as its dict key
    /// (`__init__.py:40` `manifest.get("id", subdir.name)`). A route needs the key with the
    /// adapter: v1's `_summary_dto(cap_id, cap)` (`api/endpoints/capabilities.py:86-104`)
    /// passes the key in as the body's `id` and as the `ToolConfig` lookup prefix for
    /// `last_sync_at`, so an id read back off the adapter is a second source of truth.
    #[must_use]
    pub fn entries(&self) -> Vec<(String, Arc<dyn AbstractCapability>)> {
        self.entries
            .iter()
            .map(|(id, cap)| (id.clone(), Arc::clone(cap)))
            .collect()
    }

    pub fn all(&self) -> Vec<Arc<dyn AbstractCapability>> {
        self.entries
            .iter()
            .map(|(_, cap)| Arc::clone(cap))
            .collect()
    }

    /// Every capability that reports itself configured gets `connect()`; v1 does
    /// the same from the dashboard/monitor start-up path. A capability that
    /// cannot reach its service returns `false` and stays usable for a retry —
    /// `connect` never raises on transient errors (`base.py:58-64`).
    pub fn connect_all(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, cap)| cap.connect())
            .map(|(id, _)| id.clone())
            .collect()
    }
}

impl CapabilitySource for CapabilityRegistry {
    fn get(&self, key: &str) -> Option<Arc<dyn AbstractCapability>> {
        CapabilityRegistry::get(self, key)
    }
}

/// v1 `FileMapperService.get_capabilities_path(...)` — the packages live under a
/// data directory that differs per install, so the root is injected.
pub trait ManifestReader: Send + Sync {
    fn capability_path(&self, package: &str) -> PathBuf;

    fn exists(&self, path: &std::path::Path) -> bool;

    fn read(&self, path: &std::path::Path) -> Result<serde_json::Value, std::io::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::capability::CapabilityConfigError;
    use std::path::{Path, PathBuf};

    struct Stub;
    impl AbstractCapability for Stub {
        fn manifest_path(&self) -> PathBuf {
            PathBuf::from("x/manifest.yaml")
        }
        fn connection_state(&self) -> &crate::agent::capability::ConnectionState {
            static STATE: std::sync::OnceLock<crate::agent::capability::ConnectionState> =
                std::sync::OnceLock::new();
            STATE.get_or_init(crate::agent::capability::ConnectionState::default)
        }
        fn manifest_cache(&self) -> &crate::agent::capability::ManifestCache {
            static CACHE: std::sync::OnceLock<crate::agent::capability::ManifestCache> =
                std::sync::OnceLock::new();
            CACHE.get_or_init(crate::agent::capability::ManifestCache::default)
        }
        fn get_id(&self) -> String {
            "stub".to_string()
        }
        fn configure(
            &self,
            _credentials: &serde_json::Map<String, serde_json::Value>,
        ) -> Result<(), CapabilityConfigError> {
            Ok(())
        }
        fn connect(&self) -> bool {
            true
        }
        fn disconnect(&self) {}
        fn ingest(&self) -> Vec<serde_json::Value> {
            Vec::new()
        }
        fn understand(&self, items: &[serde_json::Value]) -> Vec<serde_json::Value> {
            items.to_vec()
        }
        fn do_monitor(&self) {}
        fn get_tools(&self) -> Vec<crate::agent::capability::ToolHandler> {
            Vec::new()
        }
    }

    struct NoManifests;
    impl ManifestReader for NoManifests {
        fn capability_path(&self, package: &str) -> PathBuf {
            PathBuf::from("/nope").join(package).join("manifest.yaml")
        }
        fn exists(&self, _path: &Path) -> bool {
            false
        }
        fn read(&self, _path: &Path) -> Result<serde_json::Value, std::io::Error> {
            Err(std::io::Error::other("no manifest"))
        }
    }

    #[test]
    fn a_package_without_a_manifest_is_skipped_not_loaded() {
        let wired = vec![Wired {
            package: "home_capability",
            id: "home",
            build: Arc::new(|| Arc::new(Stub)),
        }];
        let registry = CapabilityRegistry::load(&NoManifests, wired);
        assert!(registry.all().is_empty());
        assert_eq!(registry.skipped(), ["home_capability"]);
    }
}
