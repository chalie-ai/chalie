// v1: backend/abilities/_capability.py, backend/capabilities/base.py

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};

use crate::vault::VaultError;

use super::ability::{Ability, Call};
use super::params::truthy;
use super::result::ToolResult;

/// v1 `capabilities.load_capabilities().get(CAPABILITY_KEY)` — the capability
/// layer (a later wave) resolves a key to a capability.
pub trait CapabilitySource: Send + Sync {
    fn get(&self, key: &str) -> Option<Arc<dyn AbstractCapability>>;
}

/// The capability handler callable: `handler(handler_params, telemetry, **handler_kwargs) -> dict`.
pub type Handler =
    Arc<dyn Fn(&Map<String, Value>, Option<&Value>, &Map<String, Value>) -> Value + Send + Sync>;

/// One entry of v1 `get_tools()`: `name`, `handler`, `parameters` (plus whatever
/// a plugin adds, e.g. `description`, `timeout`).
pub struct ToolHandler {
    pub name: String,
    pub handler: Handler,
    pub parameters: Map<String, Value>,
}

/// v1 `contracts/params/capability_params_bag.py::CapabilityParamsBag`.
#[derive(Clone, Debug, Default)]
pub struct CapabilityParams {
    pub action: Option<String>,
    pub extra: Map<String, Value>,
}

impl CapabilityParams {
    pub fn from_params(params: &Value) -> Self {
        let raw = params.get("action");
        Self {
            action: raw.and_then(action_text),
            extra: params
                .as_object()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|(key, _)| !key.starts_with('_') && key != "action")
                .collect(),
        }
    }
}

/// v1 `str(raw).lower()` — a non-string action survives as its text so the
/// unknown-action ladder can name every real action back to the model.
fn action_text(raw: &Value) -> Option<String> {
    match raw {
        Value::Null => None,
        Value::String(text) => Some(text.to_lowercase()),
        other => Some(value_text(other).to_lowercase()),
    }
}

/// v1 `str(value)` on the error payload.
pub fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// v1 `str.capitalize()` on the tool name in the not-connected message.
fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
        None => String::new(),
    }
}

pub trait CapabilityAbility: Ability {
    /// v1 `CAPABILITY_KEY`.
    fn capability_key(&self) -> String;

    /// v1 `ACTION_HANDLERS` — declaration order is the `valid=` ladder order.
    fn action_handlers(&self) -> Vec<(String, String)>;

    /// v1 `DEFAULT_ACTION` — stands in for an OMITTED action only.
    fn default_action(&self) -> String {
        String::new()
    }

    /// v1 `NOT_CONNECTED_HINT`.
    fn not_connected_hint(&self) -> String {
        "Configure it in the Brain dashboard.".to_string()
    }

    fn resolve_action(&self, params: &CapabilityParams) -> String {
        match &params.action {
            Some(action) => action.clone(),
            None => self.default_action(),
        }
    }

    /// v1 `_dispatch`.
    #[allow(clippy::too_many_arguments)]
    fn dispatch(
        &self,
        capabilities: &dyn CapabilitySource,
        action: &str,
        handler_params: &Map<String, Value>,
        handler_kwargs: &Map<String, Value>,
        telemetry: Option<&Value>,
    ) -> ToolResult {
        let cap = match capabilities.get(&self.capability_key()) {
            Some(cap) if cap.is_connected() => cap,
            _ => {
                return ToolResult::err(
                    &format!("{} capability not connected.", capitalize(&self.name())),
                    "not-connected",
                    Some(self.not_connected_hint()),
                    Vec::new(),
                    action_meta(action),
                );
            }
        };

        let handlers = self.action_handlers();
        let Some(handler_name) = handlers
            .iter()
            .find(|(action_key, _)| action_key == action)
            .map(|(_, handler)| handler.clone())
        else {
            return ToolResult::err(
                &format!("Unknown {} action: {action}", self.name()),
                "unknown-action",
                None,
                handlers
                    .into_iter()
                    .map(|(action_key, _)| action_key)
                    .collect(),
                action_meta(action),
            );
        };

        let Some(tool) = cap
            .get_tools()
            .into_iter()
            .find(|tool| tool.name == handler_name)
        else {
            return ToolResult::err(
                &format!(
                    "Handler '{handler_name}' not available — the required protocol may not be connected."
                ),
                "handler-unavailable",
                None,
                Vec::new(),
                action_meta(action),
            );
        };

        let result = (tool.handler)(handler_params, telemetry, handler_kwargs);

        // A handler signals failure with a truthy `error` key; wrapping it in `ok`
        // would hide the failure from the model and from the repeat-error steer.
        if let Some(error) = result.get("error").filter(|error| truthy(error)) {
            return ToolResult::err(
                &value_text(error),
                "capability-error",
                None,
                Vec::new(),
                action_meta(action),
            );
        }

        ToolResult::ok(result, None, action_meta(action))
    }

    /// v1 `run(params)`; the capability source is the seam for `load_capabilities()`.
    fn run_capability(
        &self,
        params: &Value,
        telemetry: Option<&Value>,
        capabilities: &dyn CapabilitySource,
    ) -> ToolResult {
        let params = CapabilityParams::from_params(params);
        let extra = params.extra.clone();
        self.dispatch(
            capabilities,
            &self.resolve_action(&params),
            &extra,
            &Map::new(),
            telemetry,
        )
    }
}

fn action_meta(action: &str) -> Map<String, Value> {
    let mut meta = Map::new();
    meta.insert("action".to_string(), Value::String(action.to_string()));
    meta
}

/// v1 keeps `run` on the ability itself; a capability-backed ability reaches the
/// ACT loop through this so the caller supplies the capability source.
pub fn capability_call<A: CapabilityAbility + ?Sized>(
    ability: &A,
    params: &Value,
    call: &mut Call<'_>,
    capabilities: &dyn CapabilitySource,
) -> ToolResult {
    let telemetry = call.telemetry.clone();
    ability.run_capability(params, telemetry.as_ref(), capabilities)
}

// ---------------------------------------------------------------------------
// v1: backend/capabilities/base.py
// ---------------------------------------------------------------------------

/// v1 `self._connected` — set by a plugin's `connect`/`disconnect`, never persisted.
#[derive(Debug, Default)]
pub struct ConnectionState(AtomicBool);

impl ConnectionState {
    pub fn set_connected(&self, connected: bool) {
        self.0.store(connected, Ordering::SeqCst);
    }

    pub fn connected(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// v1 `self._manifest_cache`.
#[derive(Debug, Default)]
pub struct ManifestCache(OnceLock<Value>);

impl ManifestCache {
    pub fn get(&self, path: &Path, source: &dyn ManifestSource) -> Result<Value, io::Error> {
        if let Some(cached) = self.0.get() {
            return Ok(cached.clone());
        }
        let manifest = source.read(path)?;
        let _ = self.0.set(manifest.clone());
        Ok(manifest)
    }
}

/// v1 `yaml.safe_load(open(self._manifest_path))` — no YAML parser is in the v2
/// dependency set, so the caller reads the manifest and hands back parsed JSON.
pub trait ManifestSource: Send + Sync {
    fn read(&self, path: &Path) -> Result<Value, io::Error>;
}

/// v1 `models.tool_config.ToolConfig` + `services.vault_service`: encrypt with
/// AES-256-GCM, base64 the blob, keep the row in `tool_configs`. The unlocked
/// vault is a later wave in v2, so the store is supplied by the caller.
pub trait CredentialStore: Send + Sync {
    fn set_encrypted(&self, tool_name: &str, key: &str, value: &str) -> Result<(), VaultError>;

    fn get_encrypted(&self, tool_name: &str, key: &str) -> Result<Option<String>, VaultError>;

    fn delete_all(&self, tool_name: &str, keep: &[String]) -> Result<(), VaultError>;
}

/// v1 `actions/capabilities/setup.py:44-52` — the `SetupFailureReason` literals, and the
/// four words the setup route puts in the response's `reason` field so a client can word the
/// failure itself instead of parsing an error sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupReason {
    /// v1 `:61-63` — a `requests.HTTPError` whose status was 401 or 403.
    CredentialsRejected,
    /// v1 `:64-65` — an `SSLError` carrying `CERTIFICATE_VERIFY_FAILED`.
    CertificateUntrusted,
    /// v1 `:66` — a `ConnectionError` or a `Timeout`.
    Unreachable,
    /// v1 `:67` — the fall-through, and what the route answers when a package raised
    /// without naming a cause.
    InvalidConfiguration,
}

impl SetupReason {
    /// The wire spelling: v1's `Literal[...]` values are snake_case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CredentialsRejected => "credentials_rejected",
            Self::CertificateUntrusted => "certificate_untrusted",
            Self::Unreachable => "unreachable",
            Self::InvalidConfiguration => "invalid_configuration",
        }
    }
}

/// v1 `configure` raising `ValueError` with a descriptive message.
///
/// v1 carries the reason in the *exception type* its `__cause__` chain holds
/// (`setup.py:59-67`); Rust has no exception chain to walk out of a trait method, so a
/// package names the reason when it knows one and leaves `None` when it does not. `None`
/// is not a gap in the message: the route resolves it to `InvalidConfiguration`, which is
/// exactly v1's own fall-through for an unrecognised cause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityConfigError {
    pub message: String,
    pub reason: Option<SetupReason>,
    /// Set only by [`From<VaultError>`]. v1's `VaultLockedError` is a `ChalieException`
    /// (`exceptions/exception.py:159`, whose base is `Exception`, **not** `ValueError`), so it
    /// escapes `setup.py`'s inner `except ValueError` and the outer handler turns it into a
    /// 403 (`api/actions/capabilities/setup.py:118-121`). Flattening the vault's message into a
    /// config error would answer 422 `invalid_configuration` where v1 answers 403 — so the
    /// distinction rides on this field rather than on the string.
    pub vault_locked: bool,
}

impl CapabilityConfigError {
    /// A failure that names no cause — v1's `raise ValueError("...")`.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            reason: None,
            vault_locked: false,
        }
    }

    /// A failure whose cause the package recognised, e.g. an `HttpFetch` error that said
    /// `unreachable` or `cert_refused`.
    #[must_use]
    pub fn with_reason(message: impl Into<String>, reason: SetupReason) -> Self {
        Self {
            message: message.into(),
            reason: Some(reason),
            vault_locked: false,
        }
    }
}

impl std::fmt::Display for CapabilityConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CapabilityConfigError {}

/// v1 lets a vault failure escape `configure` unchanged (`base.py:133-144`
/// re-raises after logging); `configure` can only report a `ValueError`, so the
/// vault's message becomes the config error's message rather than being swallowed.
impl From<VaultError> for CapabilityConfigError {
    fn from(error: VaultError) -> Self {
        Self {
            vault_locked: matches!(error, VaultError::Locked),
            ..Self::new(error.to_string())
        }
    }
}

/// v1 `base.py:110-200`: the three concrete helpers the ABC gives every capability,
/// all keyed by `get_id()`. They are free functions taking the id because the
/// Telegram setup thread holds only the inner `Arc`, not a `&dyn AbstractCapability`,
/// and still has to write the same rows.
pub fn store_credential(
    id: &str,
    store: &dyn CredentialStore,
    key: &str,
    value: &str,
) -> Result<(), VaultError> {
    store.set_encrypted(id, key, value).inspect_err(|error| {
        laravel::report(laravel::Error::msg(format!(
            "[{id}] store_credential({key:?}) failed: {error}"
        )));
    })
}

/// A locked vault is not an absent credential: it propagates so the caller can
/// answer "unlock the vault" instead of treating the credential as missing.
pub fn load_credential(
    id: &str,
    store: &dyn CredentialStore,
    key: &str,
) -> Result<Option<String>, VaultError> {
    match store.get_encrypted(id, key) {
        Ok(value) => Ok(value),
        Err(error @ VaultError::Locked) => Err(error),
        Err(error) => {
            laravel::report(laravel::Error::msg(format!(
                "[{id}] load_credential({key:?}) failed (returning None): {error}"
            )));
            Ok(None)
        }
    }
}

/// v1 `base.py:181-198` logs and swallows: a row that will not go is not a reason
/// to fail the disconnect.
pub fn delete_credentials(id: &str, store: &dyn CredentialStore, keep: &[String]) {
    if let Err(error) = store.delete_all(id, keep) {
        laravel::report(laravel::Error::msg(format!(
            "[{id}] delete_credentials() failed: {error}"
        )));
    }
}

pub trait AbstractCapability: Send + Sync {
    /// v1 `__init__(manifest_path)`.
    fn manifest_path(&self) -> PathBuf;

    fn connection_state(&self) -> &ConnectionState;

    fn manifest_cache(&self) -> &ManifestCache;

    fn get_id(&self) -> String;

    fn configure(&self, credentials: &Map<String, Value>) -> Result<(), CapabilityConfigError>;

    /// Updates `connection_state` and returns the outcome; no raising on transient errors.
    fn connect(&self) -> bool;

    fn disconnect(&self);

    fn ingest(&self) -> Vec<Value>;

    fn understand(&self, items: &[Value]) -> Vec<Value>;

    fn do_monitor(&self);

    fn monitor(&self) {
        self.do_monitor();
    }

    fn get_tools(&self) -> Vec<ToolHandler>;

    fn get_manifest(&self, source: &dyn ManifestSource) -> Result<Value, io::Error> {
        self.manifest_cache().get(&self.manifest_path(), source)
    }

    fn store_credential(
        &self,
        store: &dyn CredentialStore,
        key: &str,
        value: &str,
    ) -> Result<(), VaultError> {
        store_credential(&self.get_id(), store, key, value)
    }

    /// A locked vault is not an absent credential: it propagates so the caller can
    /// answer "unlock the vault" instead of treating the credential as missing.
    fn load_credential(
        &self,
        store: &dyn CredentialStore,
        key: &str,
    ) -> Result<Option<String>, VaultError> {
        load_credential(&self.get_id(), store, key)
    }

    fn delete_credentials(&self, store: &dyn CredentialStore, keep: &[String]) {
        delete_credentials(&self.get_id(), store, keep)
    }

    fn unavailable_reason(&self) -> Option<String> {
        None
    }

    fn status_note(&self) -> Option<String> {
        None
    }

    fn setup_pending(&self) -> bool {
        false
    }

    fn setup_code(&self) -> Option<String> {
        None
    }

    fn is_connected(&self) -> bool {
        self.connection_state().connected()
    }
}
