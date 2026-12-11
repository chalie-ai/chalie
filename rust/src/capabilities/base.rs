//! The base *struct* the capability packages compose — the concrete half of v1
//! `capabilities/base.py`.
//!
//! v1's `AbstractCapability` (`base.py:24-232`) is one class holding the manifest
//! path, the in-memory `_connected` flag, the manifest cache and the credential
//! helpers, and every package subclasses it. Wave 1 turned the interface into
//! `agent::capability::AbstractCapability` (`agent/capability.rs:282-377`) with
//! the state types beside it (`ConnectionState` :226, `ManifestCache` :240,
//! `ManifestSource` :255, `CredentialStore` :262). A Rust trait cannot hold those
//! fields, so this is where they live: each capability embeds one
//! [`CapabilityCommon`] and its trait impls delegate to it, then append only the
//! package's own delta — the same template-method shape as `agent::prompt::Prompted`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::agent::capability::{ConnectionState, CredentialStore, ManifestCache, ManifestSource};

/// v1's default not-connected wording, spelled out on each capability card in the
/// Brain dashboard; `CapabilityAbility::not_connected_hint`
/// (`agent/capability.rs:97-100`) is the per-capability override.
pub const NOT_CONNECTED: &str = "Configure it in the Brain dashboard.";

/// What every v1 capability holds. Children do not re-declare any of it.
pub struct CapabilityCommon {
    manifest_path: PathBuf,
    state: ConnectionState,
    manifest: ManifestCache,
    credentials: Arc<dyn CredentialStore>,
    manifests: Arc<dyn ManifestSource>,
}

impl CapabilityCommon {
    /// v1 `__init__(manifest_path)` (`base.py:26-38`) plus the two services v1
    /// reaches through module-level singletons (the vault, and the YAML read at
    /// `base.py:104-108`), which v2 injects instead.
    pub fn new(
        manifest_path: impl Into<PathBuf>,
        credentials: Arc<dyn CredentialStore>,
        manifests: Arc<dyn ManifestSource>,
    ) -> Self {
        Self {
            manifest_path: manifest_path.into(),
            state: ConnectionState::default(),
            manifest: ManifestCache::default(),
            credentials,
            manifests,
        }
    }

    pub fn manifest_path(&self) -> &Path {
        &self.manifest_path
    }

    pub fn connection_state(&self) -> &ConnectionState {
        &self.state
    }

    pub fn manifest_cache(&self) -> &ManifestCache {
        &self.manifest
    }

    pub fn credentials(&self) -> &dyn CredentialStore {
        self.credentials.as_ref()
    }

    pub fn manifest_source(&self) -> &dyn ManifestSource {
        self.manifests.as_ref()
    }

    /// v1 `is_connected()` (`base.py:222-232`) — the in-memory flag, never
    /// persisted across restarts.
    pub fn connected(&self) -> bool {
        self.state.connected()
    }

    /// v1 `self._connected = …` inside a package's `connect`/`disconnect`.
    pub fn set_connected(&self, connected: bool) {
        self.state.set_connected(connected);
    }

    /// The body every v1 handler returns when the capability is down: the
    /// `_require_connection` body at `home_capability/capability.py:129-133` and
    /// the `_NOT_CONNECTED` line at `imessage_capability/capability.py:35`.
    pub fn not_connected(label: &str, hint: &str) -> Value {
        let mut body = Map::new();
        body.insert(
            "error".to_string(),
            Value::String(format!("{label} is not connected. {hint}")),
        );
        Value::Object(body)
    }

    /// The shared guard at the top of every tool handler: `Ok(())` means the
    /// capability is live, `Err(body)` is the not-connected body to return.
    /// Keeping it one result-returning call, rather than an `if` copied into each
    /// handler, is what stops the guard becoming a dozen parallel branches.
    pub fn require_connected(&self, label: &str, hint: &str) -> Result<(), Value> {
        if self.connected() {
            Ok(())
        } else {
            Err(Self::not_connected(label, hint))
        }
    }
}

/// v1's tool `parameters` mapping — a flat `{key: {"type": "string", "description": …}}`,
/// not a JSON-Schema `properties` object: `imessage_capability/capability.py:229-233`,
/// `mail_capability/capability.py:1008-1044`. It lives on the base so the packages
/// do not each re-type it.
pub fn string_fields(fields: &[(&str, &str)]) -> Map<String, Value> {
    let mut parameters = Map::new();
    for (name, description) in fields {
        let mut field = Map::new();
        field.insert("type".to_string(), Value::String("string".to_string()));
        field.insert(
            "description".to_string(),
            Value::String((*description).to_string()),
        );
        parameters.insert((*name).to_string(), Value::Object(field));
    }
    parameters
}

/// v1 `str(params.get(key) or "")`: a missing key, a null, an empty string, a zero
/// and a false all read as "not given" (`imessage_capability/capability.py:227`);
/// anything else reaches the handler as the text Python's `str()` would print.
pub fn text_field(params: &Map<String, Value>, key: &str) -> String {
    params
        .get(key)
        .filter(|value| crate::agent::params::truthy(value))
        .map(crate::agent::capability::value_text)
        .unwrap_or_default()
}

/// v1 `str(credentials.get(key) or "").strip()` (`imessage_capability/capability.py:143`,
/// `mail_capability/capability.py:132-140`).
pub fn given_field(credentials: &Map<String, Value>, key: &str) -> String {
    text_field(credentials, key).trim().to_string()
}

/// One tool parameter with the three keys a v1 card may carry: `type`,
/// `description`, and the optional `enum` and `default` —
/// `ubiquiti_capability/capability.py:266-322` is where the last two appear, and mail's
/// card (`mail_capability/capability.py:1008-1044`) uses the same shape. The map stays
/// flat, as [`string_fields`] leaves it; this is that map with the two extra keys.
pub struct Field {
    name: &'static str,
    kind: &'static str,
    description: &'static str,
    enumerates: &'static [&'static str],
    default: Option<Value>,
}

impl Field {
    pub fn string(name: &'static str, description: &'static str) -> Self {
        Self::new(name, "string", description)
    }

    pub fn boolean(name: &'static str, description: &'static str) -> Self {
        Self::new(name, "boolean", description)
    }

    pub fn integer(name: &'static str, description: &'static str) -> Self {
        Self::new(name, "integer", description)
    }

    pub fn object(name: &'static str, description: &'static str) -> Self {
        Self::new(name, "object", description)
    }

    fn new(name: &'static str, kind: &'static str, description: &'static str) -> Self {
        Self {
            name,
            kind,
            description,
            enumerates: &[],
            default: None,
        }
    }

    /// v1 `"enum": ["list", "update"]` (`capability.py:302,308,315`).
    pub fn enumerated(mut self, values: &'static [&'static str]) -> Self {
        self.enumerates = values;
        self
    }

    /// v1 `"default": True` / `"default": 60` (`capability.py:272,320`).
    pub fn defaulted(mut self, value: Value) -> Self {
        self.default = Some(value);
        self
    }

    fn into_entry(self) -> (String, Value) {
        let mut field = Map::new();
        field.insert("type".to_string(), Value::String(self.kind.to_string()));
        field.insert(
            "description".to_string(),
            Value::String(self.description.to_string()),
        );
        if !self.enumerates.is_empty() {
            field.insert(
                "enum".to_string(),
                Value::Array(
                    self.enumerates
                        .iter()
                        .map(|value| Value::String((*value).to_string()))
                        .collect(),
                ),
            );
        }
        if let Some(default) = self.default {
            field.insert("default".to_string(), default);
        }
        (self.name.to_string(), Value::Object(field))
    }
}

/// v1 `get_tools()[i]["parameters"]` for a card richer than [`string_fields`].
pub fn parameter_map(fields: Vec<Field>) -> Map<String, Value> {
    fields.into_iter().map(Field::into_entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::VaultError;

    struct NullStore;
    impl CredentialStore for NullStore {
        fn set_encrypted(&self, _: &str, _: &str, _: &str) -> Result<(), VaultError> {
            Ok(())
        }
        fn get_encrypted(&self, _: &str, _: &str) -> Result<Option<String>, VaultError> {
            Ok(None)
        }
        fn delete_all(&self, _: &str, _: &[String]) -> Result<(), VaultError> {
            Ok(())
        }
    }

    struct NullManifests;
    impl ManifestSource for NullManifests {
        fn read(&self, _: &Path) -> Result<Value, std::io::Error> {
            Err(std::io::Error::other("none"))
        }
    }

    /// One instance per test, never a shared one.
    ///
    /// `set_connected` writes through `ConnectionState`'s `AtomicBool`, so a
    /// process-wide fixture let the two guard tests race: whichever stored last
    /// decided both assertions, and the suite became a coin flip on libtest's thread
    /// interleaving. `new` hands back an owned value and the atomic takes `&self`, so
    /// sharing bought nothing but the race.
    fn common() -> CapabilityCommon {
        CapabilityCommon::new(
            "/nope/manifest.yaml",
            Arc::new(NullStore),
            Arc::new(NullManifests),
        )
    }

    #[test]
    fn connection_state_starts_down_and_the_guard_says_so() {
        let common = common();
        let guard = common.require_connected("Home Assistant", NOT_CONNECTED);
        assert!(guard.is_err());
        let body = guard.err().unwrap_or(Value::Null);
        assert_eq!(
            body["error"],
            "Home Assistant is not connected. Configure it in the Brain dashboard."
        );
    }

    #[test]
    fn the_parameter_map_is_flat_as_v1_writes_it() {
        let parameters = string_fields(&[("message", "The text to send.")]);
        assert_eq!(parameters["message"]["type"], "string");
        assert_eq!(parameters["message"]["description"], "The text to send.");
        assert!(parameters.get("properties").is_none());
    }

    #[test]
    fn a_falsy_param_reads_as_an_empty_text() {
        let mut params = Map::new();
        params.insert("zero".to_string(), Value::from(0));
        params.insert("blank".to_string(), Value::String(String::new()));
        params.insert("text".to_string(), Value::String("  hi ".to_string()));
        assert_eq!(text_field(&params, "zero"), "");
        assert_eq!(text_field(&params, "blank"), "");
        assert_eq!(text_field(&params, "missing"), "");
        assert_eq!(text_field(&params, "text"), "  hi ");
        assert_eq!(given_field(&params, "text"), "hi");
    }

    #[test]
    fn the_guard_passes_once_connected() {
        let common = common();
        common.set_connected(true);
        assert!(
            common
                .require_connected("Home Assistant", NOT_CONNECTED)
                .is_ok()
        );
    }
}
