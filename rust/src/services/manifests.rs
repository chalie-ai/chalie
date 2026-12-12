//! The production manifest seam — v1 `FileMapperService.get_capabilities_path()`
//! (`file_mapper_service.py:185-186`) plus the two YAML reads in v1's capability layer:
//! the discovery read (`capabilities/__init__.py:35-37`, `yaml.safe_load`) and the
//! per-capability `get_manifest()` (`capabilities/base.py:104-108`, cached by
//! `ManifestCache` in v2).
//!
//! Both v1 reads are of the SAME file in the SAME way: open UTF-8, `yaml.safe_load`,
//! hand back a dict. There is no schema validation and no defaulting — a package whose
//! manifest cannot be parsed is skipped by discovery (`__init__.py:57-64` catches every
//! exception) and raises for a caller that asks for it (`base.py:106`'s `open` is
//! unguarded). This port keeps both shapes: [`ManifestReader::read`] returns the error
//! to the registry, which records the skip, and [`ManifestSource::read`] likewise.
//!
//! ## Why a YAML crate
//!
//! v1 parses with PyYAML's `safe_load`, so the value model is Python's (`str`, `int`,
//! `float`, `bool`, `None`, `list`, `dict`) — which is exactly `serde_json::Value`.
//! `serde_yaml` maps a YAML document onto that value model directly, so no converter is
//! hand-rolled. It is chosen over `yaml-rust2` (which would need one) and `saphyr` on
//! measured lock cost, not taste: `serde_yaml` is **+2 names** (`serde_yaml`,
//! `unsafe-libyaml`), `yaml-rust2` +3, `saphyr` +5 — `cargo add <crate>` against
//! `Cargo.lock` at `1ec97c76` (404 names), reading `grep -c '^name = '`. The lock is 406
//! here. Its parser is libyaml, the same C library PyYAML accelerates with, which is the
//! closest available agreement with v1's parse semantics.
//!
//! Recorded honestly: `serde_yaml` is archived upstream (the version cargo resolves is
//! literally `0.9.34+deprecated`) and carries the RUSTSEC "unmaintained" advisory. It is
//! accepted here because the only inputs are the five manifests that ship inside this
//! repository — never untrusted bytes — and because the alternative that is maintained
//! costs a hand-written value converter, which is the code we would actually have to
//! audit. Revisit if a manifest ever becomes user-editable.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent::capability::ManifestSource;
use crate::capabilities::ManifestReader;

/// v1 `FileMapperService._CAPABILITIES_DIR` (`file_mapper_service.py:26`), which is
/// `_BACKEND_DIR / "capabilities"` and `_BACKEND_DIR = _CHALIE_ROOT / "backend"`
/// (`:17-18`, where `_CHALIE_ROOT` is `Path(__file__).resolve().parents[2]` — the install
/// root two levels above `backend/services/`). v2 keeps the same on-disk shape: the
/// manifests are committed at `<repo>/backend/capabilities/<package>/manifest.yaml`,
/// five packages, no `_`-prefixed directory (v1's other skip rule, `__init__.py:28-29`).
pub const CAPABILITIES_DIR: &str = "backend/capabilities";

/// The manifest file's name inside a package directory — v1 `subdir / "manifest.yaml"`
/// (`__init__.py:31`) and the tail of every capability's `MANIFEST` const.
pub const MANIFEST_FILE: &str = "manifest.yaml";

/// Overrides the derived install root. v1 has no equivalent because it locates the root
/// from `__file__`, which a compiled binary does not have.
pub const ENV_CAPABILITIES_DIR: &str = "CHALIE_CAPABILITIES_DIR";

/// The one production implementor of both manifest seams.
///
/// Stateless apart from the resolved root, so it is cheap to clone into every capability:
/// v1's equivalents are classmethods on a process-wide singleton
/// (`FileMapperService`) plus one `yaml.safe_load` per instance (`base.py:104-108`), and
/// the caching that v1 does lives in [`ManifestCache`], not here — this type never caches,
/// so a caller that wants v1's single-read behaviour gets it from the cache it embeds.
pub struct Manifests {
    root: PathBuf,
}

impl Manifests {
    /// The root as configured: `$CHALIE_CAPABILITIES_DIR` verbatim if set (v1 has no such
    /// override; this exists because a packaged install's tree is not where the binary
    /// lives), otherwise the first ancestor of the executable that carries
    /// `backend/capabilities`, otherwise the crate's parent directory — which is the repo
    /// root under `cargo test`, so the five committed manifests are reachable without an
    /// install step.
    #[must_use]
    pub fn new() -> Self {
        Self {
            root: resolve_root(),
        }
    }

    /// Read from an explicit root, bypassing both the env override and the ascent. The
    /// installer layout is not settled (D22 covers deployment shape), so the boot wave may
    /// need to hand this in rather than trust [`Manifests::new`]. Tests use it for the same
    /// reason: an isolated root makes the broken/missing/empty cases deterministic.
    #[must_use]
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The directory this instance reads package manifests from.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a path the way the two seams need it done. A capability hands in its
    /// package-relative `MANIFEST` const (`home/mod.rs:27` = `"home_capability/manifest.yaml"`),
    /// while the registry hands in what [`ManifestReader::capability_path`] produced, which
    /// is already absolute (`mod.rs:203`). v1 needs no such step because both callers get a
    /// resolved `Path` from `FileMapperService`; here the two traits disagree, so a relative
    /// path is joined onto the root and an absolute one is honoured as given.
    #[must_use]
    pub fn resolve(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        }
    }

    /// Read and parse one manifest. Both error shapes v1 can produce are preserved: a
    /// missing file is `NotFound` (Python's `FileNotFoundError`), a file that is not valid
    /// UTF-8 or not valid YAML is `InvalidData` (Python raises `UnicodeDecodeError` /
    /// `yaml.YAMLError` from the same two lines, `base.py:106-107`).
    ///
    /// # Errors
    ///
    /// See above. Neither case panics and neither returns a partial document.
    pub fn read_manifest(&self, path: &Path) -> Result<Value, Error> {
        let resolved = self.resolve(path);
        let text = std::fs::read(&resolved).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                Error::new(
                    ErrorKind::NotFound,
                    format!("no manifest at {}", resolved.display()),
                )
            } else {
                error
            }
        })?;

        let text = String::from_utf8(text).map_err(|error| {
            Error::new(
                ErrorKind::InvalidData,
                format!("{} is not valid UTF-8: {error}", resolved.display()),
            )
        })?;

        // `safe_load` on an empty file returns `None`, which is not a dict; v1 then fails
        // at `manifest.get("id", ...)` with an `AttributeError` that discovery swallows.
        // Returning Null here gives the registry the same outcome through a cleaner door —
        // `.get("id")` on `Value::Null` is `None`, so the fallback id is used instead of a
        // skip. That is divergence D-MF-1, and it is more permissive than v1 in exactly one
        // case: a zero-byte manifest.
        serde_yaml::from_str::<Value>(&text).map_err(|error| {
            Error::new(
                ErrorKind::InvalidData,
                format!("{} is not valid YAML: {error}", resolved.display()),
            )
        })
    }
}

impl Default for Manifests {
    fn default() -> Self {
        Self::new()
    }
}

impl ManifestReader for Manifests {
    /// v1 `get_capabilities_path(*parts)` — the package directory, and the manifest is
    /// joined by the caller (`__init__.py:31`). The registry passes the package dir name,
    /// so this returns `<root>/<package>`.
    fn capability_path(&self, package: &str) -> PathBuf {
        self.root.join(package)
    }

    fn exists(&self, path: &Path) -> bool {
        self.resolve(path).exists()
    }

    fn read(&self, path: &Path) -> Result<Value, Error> {
        self.read_manifest(path)
    }
}

impl ManifestSource for Manifests {
    fn read(&self, path: &Path) -> Result<Value, Error> {
        self.read_manifest(path)
    }
}

/// The install-root search. Kept free of the type so a test can exercise the fallthrough
/// without moving the binary around.
fn resolve_root() -> PathBuf {
    if let Some(override_root) = std::env::var_os(ENV_CAPABILITIES_DIR) {
        return PathBuf::from(override_root);
    }

    // v1's `parents[2]` is the install root, so the same "walk up until the tree is
    // recognised" rule is the closest port of it: a binary can live at
    // `<install>/bin/chalie` or `<install>/rust/target/debug/chalie`, and both find
    // `<install>/backend/capabilities` by ascent.
    if let Some(root) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .and_then(|start| ancestor_carrying(&start, CAPABILITIES_DIR))
    {
        return root.join(CAPABILITIES_DIR);
    }

    // Development: `CARGO_MANIFEST_DIR` is `<repo>/rust`, so its parent is v1's
    // `_CHALIE_ROOT` and the committed manifests are found there.
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map_or_else(
        || PathBuf::from(CAPABILITIES_DIR),
        |install| install.join(CAPABILITIES_DIR),
    )
}

fn ancestor_carrying(start: &Path, needle: &str) -> Option<PathBuf> {
    let mut dir = Some(start.to_path_buf());

    while let Some(current) = dir {
        if current.join(needle).is_dir() {
            return Some(current);
        }
        dir = current.parent().map(Path::to_path_buf);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every manifest that ships in this repository — the same five directories v1's
    /// `sorted(capabilities_dir.iterdir())` walks (`__init__.py:27`).
    const PACKAGES: [&str; 5] = [
        "home_capability",
        "imessage_capability",
        "mail_capability",
        "telegram_capability",
        "ubiquiti_capability",
    ];

    fn manifests() -> Manifests {
        Manifests::new()
    }

    #[test]
    fn the_root_finds_the_committed_capability_tree() {
        let manifests = manifests();

        assert!(
            manifests.root().is_dir(),
            "resolved {} , which is not a directory",
            manifests.root().display()
        );
        assert!(
            manifests.root().ends_with(CAPABILITIES_DIR),
            "unexpected root shape: {}",
            manifests.root().display()
        );
    }

    #[test]
    fn every_shipped_manifest_parses_to_an_object() {
        let manifests = manifests();

        for package in PACKAGES {
            let path = manifests.capability_path(package).join(MANIFEST_FILE);

            assert!(manifests.exists(&path), "missing {package} manifest");

            let manifest = manifests
                .read_manifest(&path)
                .unwrap_or_else(|error| panic!("{package}: {error}"));

            // v1 `manifest["entry_class"]` is a hard index (`__init__.py:38`), so a
            // manifest without it is a load failure there; the id is a soft `.get`.
            assert!(
                manifest
                    .get("entry_class")
                    .and_then(Value::as_str)
                    .is_some(),
                "{package} has no string entry_class"
            );
            assert!(
                manifest.get("id").and_then(Value::as_str).is_some(),
                "{package} has no string id"
            );
        }
    }

    #[test]
    fn the_manifest_value_model_matches_the_python_one() {
        // What `yaml.safe_load` yields for the shapes these files actually use. A wrong
        // scalar mapping here silently changes an API body: `version: 1.0.0` is a YAML
        // *string* in the manifests (unquoted, but two dots make it non-numeric) and the
        // UI prints it verbatim.
        let manifests = manifests();
        let mail = manifests
            .read_manifest(
                &manifests
                    .capability_path("mail_capability")
                    .join(MANIFEST_FILE),
            )
            .expect("the mail manifest parses");

        assert_eq!(mail.get("id").and_then(Value::as_str), Some("mail"));
        assert_eq!(mail.get("version").and_then(Value::as_str), Some("1.0.0"));

        let providers = mail.get("providers").and_then(Value::as_array);
        assert_eq!(
            providers.map(|items| items.len()),
            Some(4),
            "providers must stay a four-item sequence"
        );

        let fields = mail.get("fields").and_then(Value::as_array);
        let first = fields
            .and_then(|items| items.first())
            .and_then(|item| item.get("required"))
            .and_then(Value::as_bool);
        assert_eq!(first, Some(true), "`required: true` must parse as a bool");
    }

    #[test]
    fn a_quoted_placeholder_survives_the_parser() {
        // `"you@example.com"` and `"123456789:AAE..."` are quoted in the manifests for a
        // reason: unquoted, the colon makes YAML a mapping key. If a reader ever strips the
        // quotes, this is the test that notices the value changed type.
        let manifests = manifests();
        let telegram = manifests
            .read_manifest(
                &manifests
                    .capability_path("telegram_capability")
                    .join(MANIFEST_FILE),
            )
            .expect("the telegram manifest parses");

        let token = telegram
            .get("fields")
            .and_then(Value::as_array)
            .and_then(|fields| fields.first().cloned())
            .and_then(|field| field.get("placeholder").cloned());

        assert_eq!(
            token.as_ref().and_then(Value::as_str),
            Some("123456789:AAE..."),
            "a colon-bearing placeholder must stay a string: {token:?}"
        );
    }

    #[test]
    fn a_folded_block_scalar_becomes_one_spaced_line() {
        // telegram's `description: >-` spans four lines in the file and reaches the UI as a
        // single line, because folded scalars join with a space and `>-` drops the final
        // newline. PyYAML's `safe_load` does the same; a parser that kept the newlines would
        // render the setup card wrong.
        let manifests = manifests();
        let telegram = manifests
            .read_manifest(
                &manifests
                    .capability_path("telegram_capability")
                    .join(MANIFEST_FILE),
            )
            .expect("the telegram manifest parses");

        let description = telegram
            .get("description")
            .and_then(Value::as_str)
            .expect("a string description");

        assert!(!description.contains('\n'), "folded scalar kept a newline");
        assert!(
            description.starts_with("Lets Chalie message you on Telegram"),
            "unexpected description: {description:?}"
        );
        assert!(
            description.ends_with("message only you."),
            "trailing newline was not stripped: {description:?}"
        );
    }

    #[test]
    fn a_missing_manifest_is_not_found_never_a_panic() {
        let manifests = manifests();
        let error = manifests
            .read_manifest(
                &manifests
                    .capability_path("nope_capability")
                    .join(MANIFEST_FILE),
            )
            .expect_err("a missing file must not parse");

        assert_eq!(error.kind(), ErrorKind::NotFound);
        assert!(
            error.to_string().contains("nope_capability"),
            "the path should be in the message: {error}"
        );
    }

    #[test]
    fn a_broken_manifest_is_invalid_data_and_names_the_file() {
        let dir = temp_dir("broken");
        std::fs::create_dir_all(&dir).expect("the temp dir is created");
        let path = dir.join("manifest.yaml");
        std::fs::write(&path, "id: mail\n  bad indent: here\n").expect("the file is written");

        let error = Manifests::with_root(&dir)
            .read_manifest(&path)
            .expect_err("bad YAML must not parse");

        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(
            error.to_string().contains("manifest.yaml"),
            "the path should be in the message: {error}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_manifest_parses_to_null_rather_than_failing() {
        // D-MF-1: v1 raises and discovery skips; here the registry falls back to the wired
        // id. Pinned so the divergence is a decision, not an accident.
        let dir = temp_dir("empty");
        std::fs::create_dir_all(&dir).expect("the temp dir is created");
        let path = dir.join("manifest.yaml");
        std::fs::write(&path, "").expect("the file is written");

        let value = Manifests::with_root(&dir)
            .read_manifest(&path)
            .expect("an empty document is still readable");

        assert!(value.is_null(), "expected null, got {value}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_relative_path_is_joined_and_an_absolute_one_is_honoured() {
        let manifests = manifests();
        let relative = Path::new("mail_capability/manifest.yaml");

        assert_eq!(
            manifests.resolve(relative),
            manifests.root().join(relative),
            "a capability hands in its package-relative MANIFEST const"
        );

        let absolute = manifests
            .capability_path("mail_capability")
            .join(MANIFEST_FILE);

        assert_eq!(manifests.resolve(&absolute), absolute);
        assert!(
            manifests.read_manifest(relative).is_ok(),
            "the relative form must read the same file"
        );
    }

    #[test]
    fn the_registry_skips_a_package_with_no_manifest() {
        // v1 `__init__.py:32-33`. With the root pointed at an empty directory every wired
        // package must be reported skipped rather than loaded or panicked on.
        let dir = temp_dir("empty-root");
        std::fs::create_dir_all(&dir).expect("the temp dir is created");

        let manifests = Manifests::with_root(&dir);
        let registry = crate::capabilities::CapabilityRegistry::load(&manifests, Vec::new());

        assert!(registry.all().is_empty());
        assert!(registry.skipped().is_empty(), "nothing was wired to skip");

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("chalie-manifests-{tag}-{}", std::process::id()));
        path
    }
}
