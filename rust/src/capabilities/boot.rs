//! The capability boot container — v1's `load_capabilities()` singleton
//! (`capabilities/__init__.py:14-15`, `_capabilities_cache`) plus the line that fills it
//! (`:24-30`). Until this file existed `wired_packages()` had zero callers anywhere in
//! `src` or `examples`, `Seams` was never constructed, and the five
//! `/api/capabilities` routes were the only honest `501`s in the crate: there was no
//! registry for them to read.
//!
//! ## What v1 does that this cannot
//!
//! v1's discovery is a directory walk. `sorted(capabilities_dir.iterdir())` finds every
//! package on disk, `importlib.import_module(f"capabilities.{name}.capability")` loads it,
//! and `getattr(module, manifest["entry_class"])()` constructs it with NO arguments
//! (`__init__.py:27-49`) — the constructor reaches the services it wants by importing them.
//! A Rust binary cannot import a class it was not compiled with, so the packages are
//! enumerated in `wired_packages` and their services are handed in as seams instead. That
//! is the fork already recorded in `rust/plan/agent-style-forks.md`; what this file adds is
//! the consequence the fork doc did not state: a package whose seam has no production
//! implementor is not loaded, and `CapabilityRegistry::skipped` never learns why, because
//! v1's skipped list comes from the walk this port does not perform. So the reason is
//! reported here, against v1's own `logger.error("Failed to load capability '%s' from %s: %s")`
//! (`__init__.py:58-64`).
//!
//! ## Why an absent seam means an absent package
//!
//! The alternative is constructing the capability against a stand-in. That is worse than it
//! sounds: `is_connected()` is what the dashboard prints and what `CapabilityAbility::dispatch`
//! gates on (`agent/capability.rs:119-127`), and a stub seam makes both say *ready* with
//! nothing behind them. v1 cannot fail that way — an unimportable package is simply not in
//! the dict. Optional seams in [`super::Seams`] are the faithful shape of that, so
//! `wired_packages` is a filter, not a list.
//!
//! ## Lifetime
//!
//! v1 keeps instances for the process lifetime so `_connected` survives between API calls
//! (`__init__.py:14-15`), and `connect_all()` is called from the start-up path rather than
//! inside `load` (`super::CapabilityRegistry::connect_all`). Both are kept: the registry
//! here is a `OnceLock`, and booting it starts **no** network traffic — a capability that
//! cannot reach its service must not be able to slow a boot.

use std::sync::{Arc, OnceLock};

use crate::services::credentials::SqlCredentialStore;
use crate::services::http::Requests;
use crate::services::manifests::Manifests;

use super::{CapabilityRegistry, NoCode, Seams, Wired, wired_packages};

/// What one boot produced: the registry **and the seams it was assembled from**.
///
/// The seams have to be retained, not just consumed. v1's `_Capability` Protocol declares
/// `get_manifest()` and `load_credential(key)` as zero-argument calls
/// (`api/endpoints/capabilities.py:36,42`) because Python capabilities reach their own
/// module globals; the Rust port passes the seam in as an argument instead
/// (`agent/capability.rs:366` `get_manifest(&self, source)`, `:381`
/// `load_credential(&self, store, key)`), which is what makes the trait object testable.
/// The cost is that a route holding only an `Arc<dyn AbstractCapability>` cannot build a
/// response body at all — no manifest, no config, no `fields`. So the container hands out
/// both halves, and the seam instances are the *same* `Arc`s the packages were built with.
pub struct Container {
    pub registry: Arc<CapabilityRegistry>,
    pub seams: Arc<Seams>,
}

/// The process-wide cache, named after the v1 global it replaces.
static CONTAINER: OnceLock<Arc<Container>> = OnceLock::new();

/// Build the seams the crate can honour today.
///
/// Each `None` is a gap with a file behind it, not a placeholder:
/// - `credentials` — v1 reads these through `ToolConfig.get_encrypted`
///   (`models/tool_config.py:88`), which needs the unlocked vault. `SqlCredentialStore`
///   implements it (`services/credentials.rs:404`), so this field is real and the four
///   packages that authenticate are each one seam away rather than two.
/// - `home_events`, `home_bridge`, `apple_script`, `telegram_api` — the I/O for those three
///   capabilities is only implemented inside `#[cfg(test)]` (`IdleEvents`, `SilentBridge`,
///   `RecordingScript`, `OneUpdate`).
/// - `code` is the exception: `NoCode` is a production type, so UniFi's 2FA ask is
///   genuinely unwired-but-present, matching the comment on [`Seams::code`].
#[must_use]
pub fn seams(manifests: Arc<Manifests>) -> Seams {
    Seams {
        // The first production implementor of a capability seam: `services::http`.
        http: Some(Arc::new(Requests::new())),
        // The credential seam landed with `SqlCredentialStore`; it holds no connection of
        // its own, so this is cheap and it is honest.
        credentials: Some(Arc::new(SqlCredentialStore::new())),
        // Blocked by one adapter underneath the mail seams, named on the field.
        mail: None,
        manifests: Some(manifests),
        home_events: None,
        home_bridge: None,
        apple_script: None,
        telegram_api: None,
        code: Some(Arc::new(NoCode)),
    }
}

/// Boot the registry, once per process. Returns the same `Arc` on every later call, which
/// is v1's `_capabilities_cache is not None` early return (`__init__.py:17-18`).
///
/// Cheap and side-effect free apart from the one report below: no capability is connected,
/// no socket is opened, no table is read.
#[must_use]
pub fn boot() -> Arc<CapabilityRegistry> {
    Arc::clone(&container().registry)
}

/// Boot if nothing has, and hand back the registry with the seams that built it.
#[must_use]
pub fn container() -> Arc<Container> {
    Arc::clone(CONTAINER.get_or_init(|| {
        let (registry, seams) = assemble();
        Arc::new(Container {
            registry: Arc::new(registry),
            seams,
        })
    }))
}

/// The container if something has already booted it, without booting it. A route uses this
/// so that no request can be the thing that decides when capability discovery happens.
#[must_use]
pub fn peek() -> Option<Arc<Container>> {
    CONTAINER.get().map(Arc::clone)
}

/// The registry if something has already booted it, without booting it. A request handler
/// uses this so a route can never be the thing that decides when capability discovery
/// happens — v1's discovery is triggered by the first caller of `load_capabilities()`,
/// which in a Rust server would be a request thread doing file I/O for four packages.
///
/// Still unread, because no package can reach it yet — but the reason is not the one this
/// comment used to give. It claimed the status methods (`is_connected()`,
/// `unavailable_reason()`, `setup_code()`, `status_note()`) existed only per package, so a
/// route could not name them through the trait object. That was wrong: all four are default
/// methods on [`AbstractCapability`] itself (`agent/capability.rs:393-411`), which is exactly
/// v1's shape — `api/endpoints/capabilities.py:35-46` declares a `_Capability` Protocol whose
/// entire surface is eleven such methods, and v1's route bodies never call anything else.
///
/// What actually keeps these five routes at `501` is upstream of the routes:
/// [`super::wired_packages`] only emits a package whose seams are all production, and
/// `HomeEvents`, `HomeStateBridge`, `AppleScript` and `TelegramApi` have no implementor
/// outside a test module, while mail's bundle waits on the `Embedder` underneath
/// `AnchorTriage`. `CredentialStore` used to be on that list; it stopped being true when
/// `SqlCredentialStore` landed, and `HttpFetch`, `ManifestSource` and `PromptedCode` never were.
/// So the
/// registry is empty at boot and there is nothing to enumerate — not an adapter gap. Two
/// smaller ones remain for the wave that lights them: this function's caller must retain the
/// [`Manifests`] it builds, because v1's bodies read `name`/`version`/`providers`/`fields`
/// through `get_manifest(source)`; and `_get_last_sync_at` needs `ToolConfig::get_value`,
/// ported in `models/tool_configs.rs`.
#[allow(dead_code)]
#[must_use]
pub fn registry() -> Option<Arc<CapabilityRegistry>> {
    CONTAINER.get().map(|entry| Arc::clone(&entry.registry))
}

/// The one place the container is assembled, split out so a test can build a fresh registry
/// without touching the process-wide cache.
#[must_use]
#[cfg(test)]
pub fn build() -> CapabilityRegistry {
    assemble().0
}

/// The one place the container is assembled, split out so a test can build a fresh registry
/// without touching the process-wide cache.
fn assemble() -> (CapabilityRegistry, Arc<Seams>) {
    let manifests = Arc::new(Manifests::new());
    let built = seams(Arc::clone(&manifests));
    let wired: Vec<Wired> = wired_packages(&built);
    let loaded = wired.iter().map(|entry| entry.package).collect::<Vec<_>>();

    let registry = CapabilityRegistry::load(manifests.as_ref(), wired);

    // Every package `wired_packages` declined to emit, named. v1 logs a failure per package
    // as discovery walks past it; this logs once for the whole set, because the reason is
    // the same for all of them until the credential seam lands.
    let mut unwired = super::PACKAGES
        .iter()
        .filter(|package| !loaded.contains(package))
        .copied()
        .collect::<Vec<_>>();
    unwired.sort_unstable();

    if !unwired.is_empty() {
        laravel::report(laravel::Error::msg(format!(
            "Capability discovery: {} package(s) not wired for want of a production seam — {}",
            unwired.len(),
            unwired.join(", ")
        )));
    }

    (registry, Arc::new(built))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_registers_only_when_every_one_of_its_seams_is_production() {
        // The rule is the port of v1's discovery loop, not a snapshot of today: v1 imports
        // every package directory and drops the ones whose constructor raises
        // (`__init__.py:57-64`); here a package is emitted only when each seam it needs has a
        // production implementor. Asserting *emptiness* used to be this test's point, and it
        // was wrong twice over — it pinned a temporary state as spec, and it assumed no
        // package could be built without the credential seam, which was only true of the
        // four that authenticate. `ubiquiti` takes http, code, credentials and manifests, and
        // all four are production, so it registers.
        let registry = build();
        let ids = registry
            .all()
            .iter()
            .map(|cap| cap.get_id())
            .collect::<Vec<_>>();

        assert_eq!(
            ids,
            vec!["ubiquiti".to_string()],
            "the wired set drifted; each absent package owes a named seam \
             (home: home_events + home_bridge, imessage: apple_script, \
             telegram: telegram_api, mail: the Embedder under EmailTriage)"
        );
        assert!(
            registry.skipped().is_empty(),
            "`skipped` is v1's missing-manifest list, not a gap list: {:?}",
            registry.skipped()
        );

        // The invariant that makes registering safe at all, and it is v1's own: a capability
        // that has never been configured reports disconnected (`base.py:37`, carried by
        // `CapabilityCommon::new` via `ConnectionState::default()`), so the dashboard shows a
        // setup card rather than a live integration. A stub seam would report the opposite.
        for cap in registry.all() {
            assert!(
                !cap.is_connected(),
                "{} registered as connected with no credential in the vault",
                cap.get_id()
            );
        }
    }

    #[test]
    fn boot_is_idempotent_and_returns_the_same_instance() {
        // v1's `_capabilities_cache` early return (`__init__.py:17-18`): the instances
        // persist so `_connected` survives across calls. A second `boot()` that rebuilt would
        // silently reset every connection flag in the process.
        let first = boot();
        let second = boot();

        assert!(
            Arc::ptr_eq(&first, &second),
            "the registry must be cached for the process lifetime"
        );
    }

    #[test]
    fn reading_the_registry_never_panics_before_or_after_boot() {
        // Whether this is `Some` depends on whether the test above landed first in the same
        // process, which cargo does not promise, so only the total behaviour is pinned: a
        // request thread calling `registry()` must get an Option, not a panic and not a
        // surprise discovery run.
        let looked = registry();

        assert!(matches!(looked, Some(_) | None));
    }

    #[test]
    fn the_seams_are_built_without_touching_the_database_or_the_network() {
        // `boot()` runs from `Application::booted`, which the framework calls before any
        // console command (`src/app.rs:18-22` says exactly why that matters for the seeders).
        // Nothing constructed here may block. The two production types are pure: an HTTP
        // client that connects per call, and a path resolver.
        let seams = seams(Arc::new(Manifests::new()));

        assert!(seams.http.is_some(), "the bridge landed at 1ec97c76");
        assert!(seams.manifests.is_some(), "the reader landed at 36443347");
        assert!(seams.code.is_some(), "NoCode is a production type");
        // `SqlCredentialStore` is production, so every package that authenticates is now
        // one seam away instead of two.
        assert!(seams.credentials.is_some(), "merged at 4825438c");
        // The mail bundle is absent for one named reason: `AnchorTriage::new` needs an
        // `Embedder`, which the providers pass owes (`tools/search/router.rs:36-41`).
        assert!(
            seams.mail.is_none(),
            "blocked on Embedder, not on mail's own seams"
        );
        assert!(seams.home_events.is_none());
        assert!(seams.home_bridge.is_none());
        assert!(seams.apple_script.is_none());
        assert!(seams.telegram_api.is_none());
    }
}
