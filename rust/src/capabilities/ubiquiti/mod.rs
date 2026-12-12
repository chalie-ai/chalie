//! UniFi — v1 `capabilities/ubiquiti_capability/` (2 files, 695 lines at tip `8e038a95`).
//!
//! v1 splits it two ways and the Rust shape keeps that: [`UbiquitiCapability`] is the
//! `agent::capability::AbstractCapability` — identity, the five setup keys, the session
//! row, the nine tools — and [`UniFiRest`](self::rest::UniFiRest) is the console client,
//! sign-in and 2FA included. The one thing v1 keeps on the capability and hands to the
//! client as a pair of callbacks, `stored` and `keep` (`capability.py:53-59`), becomes
//! [`SessionKeeper`], which implements `rest::SessionStore`.
//!
//! Nothing here reaches the console outside a tool call. v1 says why twice
//! (`capability.py:118-127`): a sign-in may wait indefinitely on the user's 2FA code, so
//! `ingest` and `_do_monitor` stay empty and the console is touched only when a model
//! asked for something.

use std::sync::{Arc, RwLock};

use serde_json::{Map, Value};

use crate::agent::capability::{
    AbstractCapability, CapabilityConfigError, ConnectionState, CredentialStore, ManifestCache,
    ManifestSource, ToolHandler, delete_credentials, load_credential, store_credential, value_text,
};
use crate::agent::params::truthy;

use super::base::{CapabilityCommon, Field, given_field, parameter_map};
use super::ports::{HttpFetch, PromptedCode};
mod rest;

use self::rest::{Console, SessionStore, UniFiRest, UniFiSession};

/// v1 `_MANIFEST_PATH` (`capability.py:19`).
pub const MANIFEST: &str = "ubiquiti_capability/manifest.yaml";
/// v1 `get_id()` (`capability.py:39-40`), the vault namespace and registry key.
pub const ID: &str = "ubiquiti";
/// v1 `_K_URL`, `_K_USERNAME`, `_K_PASSWORD`, `_K_SITE`, `_K_VERIFY_SSL`, `_K_SESSION`
/// (`capability.py:22-27`).
pub const KEY_URL: &str = "ubiquiti:url";
pub const KEY_USERNAME: &str = "ubiquiti:username";
pub const KEY_PASSWORD: &str = "ubiquiti:password";
pub const KEY_SITE: &str = "ubiquiti:site";
pub const KEY_VERIFY_SSL: &str = "ubiquiti:verify_ssl";
pub const KEY_SESSION: &str = "ubiquiti:session";
/// v1 `_site` default (`capability.py:34,97,132`).
pub const SITE_DEFAULT: &str = "default";
/// v1 `get_info`'s default target (`capability.py:216`).
const HEALTH: &str = "health";

/// v1 `_require_connection`'s line (`capability.py:171-174`).
const DOWN: &str = "Ubiquiti controller not connected. Configure it in Brain → Capabilities.";

/// v1 `self._url/_username/_password/_site/_verify_ssl` (`capability.py:32-37`), set by
/// `configure` (`:111-115`) and re-read from the vault by `connect` (`:129-133`).
#[derive(Clone, Debug, Default)]
struct UniFiConfig {
    url: String,
    username: String,
    password: String,
    site: String,
    verify_ssl: bool,
}

impl UniFiConfig {
    /// v1 `site or "default"` at every read (`capability.py:34,97,132`).
    fn site(&self) -> String {
        if self.site.is_empty() {
            SITE_DEFAULT.to_string()
        } else {
            self.site.clone()
        }
    }
}

/// v1's `self._session`, plus the vault row that survives a restart — the pair
/// `_stored_session` and `_keep_session` maintain (`capability.py:53-59`).
struct SessionKeeper {
    live: RwLock<Option<UniFiSession>>,
    vault: Arc<dyn CredentialStore>,
}

impl SessionKeeper {
    fn read(&self) -> Option<UniFiSession> {
        match self.live.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn write(&self, session: Option<UniFiSession>) {
        let mut guard = match self.live.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = session;
    }
}

impl SessionStore for SessionKeeper {
    fn stored(&self) -> Option<UniFiSession> {
        self.read()
    }

    /// v1 `_keep_session` (`capability.py:56-59`): the JSON row first, then the live
    /// session over the one it replaces. A vault that will not take the row is not a
    /// reason to lose the session in memory — v1 logs and carries on.
    fn keep(&self, session: &UniFiSession) {
        let row = serde_json::to_string(session).unwrap_or_default();
        let _ = store_credential(ID, self.vault.as_ref(), KEY_SESSION, &row);
        self.write(Some(session.clone()));
    }
}

struct UbiquitiInner {
    common: CapabilityCommon,
    rest: UniFiRest,
    config: RwLock<UniFiConfig>,
    sessions: Arc<SessionKeeper>,
    vault: Arc<dyn CredentialStore>,
}

pub struct UbiquitiCapability {
    inner: Arc<UbiquitiInner>,
}

impl UbiquitiCapability {
    pub fn new(
        http: Arc<dyn HttpFetch>,
        code: Arc<dyn PromptedCode>,
        credentials: Arc<dyn CredentialStore>,
        manifests: Arc<dyn ManifestSource>,
    ) -> Self {
        let sessions = Arc::new(SessionKeeper {
            live: RwLock::new(None),
            vault: Arc::clone(&credentials),
        });
        let common = CapabilityCommon::new(MANIFEST, Arc::clone(&credentials), manifests);
        Self {
            inner: Arc::new(UbiquitiInner {
                common,
                rest: UniFiRest::new(http, code),
                config: RwLock::new(UniFiConfig {
                    site: SITE_DEFAULT.to_string(),
                    ..Default::default()
                }),
                sessions,
                vault: credentials,
            }),
        }
    }
}

fn config_of(inner: &UbiquitiInner) -> UniFiConfig {
    match inner.config.read() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

fn set_config(inner: &UbiquitiInner, config: UniFiConfig) {
    let mut guard = match inner.config.write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    *guard = config;
}

/// v1 `_console(origin, should_stop)` (`capability.py:41-51`) — a fresh console handle per
/// tool call. `origin` and `should_stop` are the run's own: v1 threads the turn id and the
/// stop test from the caller into the code ask. v2's dispatch hands an empty kwargs map
/// (`agent/capability.rs:180`), so both are `None` until the turn-loop pass wires them —
/// a code-required sign-in then ends on v1's `_CANCELLED` line rather than hanging.
fn console(inner: &UbiquitiInner) -> Console {
    let config = config_of(inner);
    let site = config.site();
    Console {
        url: config.url,
        site,
        username: config.username,
        password: config.password,
        verify_ssl: config.verify_ssl,
        sessions: Arc::clone(&inner.sessions) as Arc<dyn SessionStore>,
        origin: None,
        stop: None,
    }
}

/// v1 `_require_connection` (`capability.py:171-174`).
fn guard(inner: &UbiquitiInner) -> Option<Value> {
    (!inner.common.connected()).then(|| {
        let mut body = Map::new();
        body.insert("error".to_string(), Value::String(DOWN.to_string()));
        Value::Object(body)
    })
}

/// v1 `_require_mac_cmd` (`capability.py:61-66`).
fn require_mac_command(params: &Map<String, Value>, action: &str) -> Option<Value> {
    let missing = if !params.get("mac").is_some_and(truthy) {
        "mac"
    } else if !params.get("command").is_some_and(truthy) {
        "command"
    } else {
        return None;
    };
    let mut body = Map::new();
    body.insert(
        "error".to_string(),
        Value::String(format!("{missing} is required for {action}")),
    );
    Some(Value::Object(body))
}

/// v1 `cast(str, params[key])` once the key is known truthy.
fn required_text(params: &Map<String, Value>, key: &str) -> String {
    params.get(key).map(value_text).unwrap_or_default()
}

/// v1 `params.get(key, "")` — a present-but-empty value is still `""`, and a missing one
/// is `""`; neither is defaulted past that.
fn given_text(params: &Map<String, Value>, key: &str) -> String {
    params
        .get(key)
        .filter(|value| !value.is_null())
        .map(value_text)
        .unwrap_or_default()
}

/// v1 `params.get(key, default)`, defaulted only when the key is absent — v1 does not
// second-guess an explicitly empty `sub_action` or `target`.
fn text_or_default(params: &Map<String, Value>, key: &str, default: &str) -> String {
    match params.get(key) {
        Some(value) => value_text(value),
        None => default.to_string(),
    }
}

/// v1 `cast(dict[str, object], params.get(key, {}))` (`capability.py:230,245,252`).
fn object_field(params: &Map<String, Value>, key: &str) -> Map<String, Value> {
    params
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// v1 `{k: v for k, v in params.items() if k not in ("action", "mac", "command")}`
/// (`capability.py:190,200`) — whatever else the model passed rides into the console body.
fn extra_params(params: &Map<String, Value>) -> Map<String, Value> {
    params
        .iter()
        .filter(|(key, _)| {
            key.as_str() != "action" && key.as_str() != "mac" && key.as_str() != "command"
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// v1's `verify_ssl` read (`capability.py:100-102`): absent means **off**, unlike the home
/// capability, because v1's Ubiquiti default is `False`. A string is off only at `"0"`,
/// `"false"` or `"no"`; anything else takes Python's truthiness.
fn verify_ssl_from(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => !matches!(text.to_lowercase().as_str(), "0" | "false" | "no"),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(_) => true,
    }
}

type ToolFn = fn(&Arc<UbiquitiInner>, &Map<String, Value>) -> Value;

/// v1's tool dicts (`capability.py:266-322`): `name`, `description`, `parameters`,
/// `handler`, `timeout` — the last two of which W1's `ToolHandler` does not carry, so the
/// card text and the per-tool timeout ride on this table (row 35 of
/// `rust/plan/agent-style-forks.md`). Note `control_device` is the one 30 s tool.
pub struct UbiquitiTool {
    pub name: &'static str,
    #[allow(dead_code)]
    pub description: &'static str,
    #[allow(dead_code)]
    pub timeout_seconds: u64,
    pub parameters: Map<String, Value>,
    run: ToolFn,
}

/// v1 `_th_list_devices` (`capability.py:163-168`).
fn tool_list_devices(inner: &Arc<UbiquitiInner>, _params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    inner.rest.list_devices(&console(inner))
}

/// v1 `_th_list_clients` (`capability.py:170-176`).
fn tool_list_clients(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    let active_only = params
        .get("active_only")
        .is_some_and(|value| value.as_bool().unwrap_or_else(|| truthy(value)));
    inner.rest.list_clients(&console(inner), active_only)
}

/// v1 `_th_get_info` (`capability.py:178-184`).
fn tool_get_info(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    inner
        .rest
        .get_info(&console(inner), &text_or_default(params, "target", HEALTH))
}

/// v1 `_th_control_client` (`capability.py:186-193`).
fn tool_control_client(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(stop) = guard(inner).or_else(|| require_mac_command(params, "control_client")) {
        return stop;
    }
    inner.rest.control_client(
        &console(inner),
        &required_text(params, "mac"),
        &required_text(params, "command"),
        &extra_params(params),
    )
}

/// v1 `_th_control_device` (`capability.py:195-203`) — `port_idx` for `power-cycle` rides
/// in `extra`, as it does in v1.
fn tool_control_device(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(stop) = guard(inner).or_else(|| require_mac_command(params, "control_device")) {
        return stop;
    }
    inner.rest.control_device(
        &console(inner),
        &required_text(params, "mac"),
        &required_text(params, "command"),
        &extra_params(params),
    )
}

/// v1 `_th_manage_wlan` (`capability.py:205-217`).
fn tool_manage_wlan(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    let sub = text_or_default(params, "sub_action", "list");
    if sub == "list" {
        return inner.rest.list_wlans(&console(inner));
    }
    if sub != "update" {
        let mut body = Map::new();
        body.insert(
            "error".to_string(),
            Value::String(format!(
                "manage_wlan supports 'list' and 'update', not '{sub}'"
            )),
        );
        return Value::Object(body);
    }
    inner.rest.update_wlan(
        &console(inner),
        &given_text(params, "wlan_id"),
        &object_field(params, "updates"),
    )
}

/// v1 `_th_manage_port_forward` (`capability.py:219-232`): anything that is not `list` or
/// `create` is read as an update — v1 has no third branch to fail on.
fn tool_manage_port_forward(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    let handle = console(inner);
    let sub = text_or_default(params, "sub_action", "list");
    if sub == "list" {
        return inner.rest.list_port_forwards(&handle);
    }
    if sub == "create" {
        return inner
            .rest
            .create_port_forward(&handle, &object_field(params, "rule"));
    }
    inner.rest.update_port_forward(
        &handle,
        &given_text(params, "rule_id"),
        &object_field(params, "updates"),
    )
}

/// v1 `_th_manage_traffic_rule` (`capability.py:234-246`).
fn tool_manage_traffic_rule(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    let sub = text_or_default(params, "sub_action", "list");
    if sub == "list" {
        return inner.rest.list_traffic_rules(&console(inner));
    }
    if sub != "update" {
        let mut body = Map::new();
        body.insert(
            "error".to_string(),
            Value::String(format!(
                "manage_traffic_rule supports 'list' and 'update', not '{sub}'"
            )),
        );
        return Value::Object(body);
    }
    inner.rest.update_traffic_rule(
        &console(inner),
        &given_text(params, "rule_id"),
        &object_field(params, "updates"),
    )
}

/// v1 `_th_authorize_guest` (`capability.py:248-268`): the KBps caps and the MB quota are
/// re-named to the console's `up`, `down` and `bytes`, and only sent when given.
fn tool_authorize_guest(inner: &Arc<UbiquitiInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    let mac = given_text(params, "mac");
    if mac.is_empty() {
        let mut body = Map::new();
        body.insert(
            "error".to_string(),
            Value::String("mac is required for authorize_guest".to_string()),
        );
        return Value::Object(body);
    }
    let mut extra = Map::new();
    extra.insert(
        "minutes".to_string(),
        params.get("minutes").cloned().unwrap_or(Value::from(60)),
    );
    for (from, into) in [
        ("up_kbps", "up"),
        ("down_kbps", "down"),
        ("quota_mb", "bytes"),
    ] {
        if let Some(value) = params.get(from).filter(|value| !value.is_null()) {
            extra.insert(into.to_string(), value.clone());
        }
    }
    inner
        .rest
        .control_client(&console(inner), &mac, "authorize-guest", &extra)
}

/// v1 `get_tools()` (`capability.py:266-322`).
pub fn tool_specs() -> Vec<UbiquitiTool> {
    vec![
        UbiquitiTool {
            name: "list_devices",
            description: "List all UniFi network devices (APs, switches, gateways) with status.",
            timeout_seconds: 15,
            parameters: Map::new(),
            run: tool_list_devices,
        },
        UbiquitiTool {
            name: "list_clients",
            description: "List devices connected to the network.",
            timeout_seconds: 15,
            parameters: parameter_map(vec![Field::boolean(
                "active_only",
                "When true, return only currently connected clients.",
            )
            .defaulted(Value::Bool(true))]),
            run: tool_list_clients,
        },
        UbiquitiTool {
            name: "get_info",
            description: "Get detailed device info by MAC address or site health overview.",
            timeout_seconds: 15,
            parameters: parameter_map(vec![Field::string(
                "target",
                "Use \"health\" for a site health summary, or a MAC address (e.g. aa:bb:cc:dd:ee:ff) for a specific device.",
            )]),
            run: tool_get_info,
        },
        UbiquitiTool {
            name: "control_client",
            description: "Block, unblock, or disconnect a network client.",
            timeout_seconds: 15,
            parameters: parameter_map(vec![
                Field::string("mac", "MAC address of the client to control."),
                Field::string(
                    "command",
                    "block-sta: block the client, unblock-sta: unblock a blocked client, kick-sta: force-disconnect the client.",
                )
                .enumerated(&["block-sta", "unblock-sta", "kick-sta"]),
            ]),
            run: tool_control_client,
        },
        UbiquitiTool {
            name: "control_device",
            description: "Restart, locate, or power-cycle a network device.",
            timeout_seconds: 30,
            parameters: parameter_map(vec![
                Field::string("mac", "MAC address of the device to control."),
                Field::string(
                    "command",
                    "restart: reboot the device, set-locate: enable locate LED, unset-locate: disable locate LED, power-cycle: power-cycle a PoE port (requires port_idx).",
                )
                .enumerated(&["restart", "set-locate", "unset-locate", "power-cycle"]),
                Field::integer("port_idx", "PoE port index; required for power-cycle command."),
            ]),
            run: tool_control_device,
        },
        UbiquitiTool {
            name: "manage_wlan",
            description: "List, enable/disable, or update WiFi networks.",
            timeout_seconds: 15,
            parameters: parameter_map(vec![
                Field::string("sub_action", "list: retrieve all WLANs; update: modify a WLAN.")
                    .enumerated(&["list", "update"]),
                Field::string("wlan_id", "WLAN ID; required for update."),
                Field::object(
                    "updates",
                    "Fields to update: enabled (bool), x_passphrase (str), name (str), hide_ssid (bool).",
                ),
            ]),
            run: tool_manage_wlan,
        },
        UbiquitiTool {
            name: "manage_port_forward",
            description: "List, create, enable/disable port forwarding rules.",
            timeout_seconds: 15,
            parameters: parameter_map(vec![
                Field::string(
                    "sub_action",
                    "list: retrieve all rules; create: add a new rule; update: modify an existing rule.",
                )
                .enumerated(&["list", "update", "create"]),
                Field::string("rule_id", "Rule ID; required for update."),
                Field::object("rule", "Port forward rule definition; required for create."),
                Field::object("updates", "Fields to update on an existing rule."),
            ]),
            run: tool_manage_port_forward,
        },
        UbiquitiTool {
            name: "manage_traffic_rule",
            description: "List or enable/disable traffic management rules.",
            timeout_seconds: 15,
            parameters: parameter_map(vec![
                Field::string(
                    "sub_action",
                    "list: retrieve all rules; update: modify a rule.",
                )
                .enumerated(&["list", "update"]),
                Field::string("rule_id", "Rule ID; required for update."),
                Field::object(
                    "updates",
                    "Fields to update on the rule (e.g. enabled).",
                ),
            ]),
            run: tool_manage_traffic_rule,
        },
        UbiquitiTool {
            name: "authorize_guest",
            description: "Authorize a guest device on the WiFi network.",
            timeout_seconds: 15,
            parameters: parameter_map(vec![
                Field::string("mac", "MAC address of the guest device to authorize."),
                Field::integer(
                    "minutes",
                    "Duration of the guest authorization in minutes.",
                )
                .defaulted(Value::from(60)),
                Field::integer("up_kbps", "Upload bandwidth cap in Kbps (optional)."),
                Field::integer("down_kbps", "Download bandwidth cap in Kbps (optional)."),
                Field::integer("quota_mb", "Total data quota in MB (optional)."),
            ]),
            run: tool_authorize_guest,
        },
    ]
}

impl AbstractCapability for UbiquitiCapability {
    fn manifest_path(&self) -> std::path::PathBuf {
        self.inner.common.manifest_path().to_path_buf()
    }

    fn connection_state(&self) -> &ConnectionState {
        self.inner.common.connection_state()
    }

    fn manifest_cache(&self) -> &ManifestCache {
        self.inner.common.manifest_cache()
    }

    fn get_id(&self) -> String {
        ID.to_string()
    }

    /// v1 `configure` (`capability.py:88-127`): validate, drop a session that belongs to
    /// another console or account, persist the five keys, and mark connected. Unlike home
    /// there is **no probe** — reaching the console may need a 2FA code, so v1 refuses to
    /// sign in during setup. v1's `ValueError`s become `CapabilityConfigError`.
    fn configure(&self, credentials: &Map<String, Value>) -> Result<(), CapabilityConfigError> {
        let url = given_field(credentials, "url")
            .trim_end_matches('/')
            .to_string();
        let username = given_field(credentials, "username");
        let password = credentials
            .get("password")
            .filter(|value| !value.is_null())
            .map(value_text)
            .unwrap_or_default();
        let site = {
            let given = given_field(credentials, "site");
            if given.is_empty() {
                SITE_DEFAULT.to_string()
            } else {
                given
            }
        };
        let verify_ssl = verify_ssl_from(credentials.get("verify_ssl"));

        if url.is_empty() {
            return Err(CapabilityConfigError::new(
                "UniFi Controller URL is required".to_string(),
            ));
        }
        if username.is_empty() || password.is_empty() {
            return Err(CapabilityConfigError::new(
                "Username and Password are required".to_string(),
            ));
        }

        // v1 `[ubiquiti] configure: url=… site=… verify_ssl=…` (`capability.py:117-120`);
        // the JSON-lines logger is a parked row, so nothing carries it yet.
        let mismatched = self
            .inner
            .sessions
            .read()
            .is_some_and(|session| !session.made_with(&url, &username));
        if mismatched {
            delete_credentials(ID, self.inner.vault.as_ref(), &[]);
            self.inner.sessions.write(None);
        }

        set_config(
            &self.inner,
            UniFiConfig {
                url: url.clone(),
                username: username.clone(),
                password: password.clone(),
                site: site.clone(),
                verify_ssl,
            },
        );

        for (key, value) in [
            (KEY_URL, url),
            (KEY_USERNAME, username),
            (KEY_PASSWORD, password),
            (KEY_SITE, site),
            (
                KEY_VERIFY_SSL,
                if verify_ssl { "1" } else { "0" }.to_string(),
            ),
        ] {
            self.store_credential(self.inner.vault.as_ref(), key, &value)?;
        }
        self.inner.common.set_connected(true);
        Ok(())
    }

    /// v1 `connect` (`capability.py:129-138`): read the five keys and the session row,
    /// and report connected on the credentials alone — no console call. A locked vault
    /// reads as not set up, which is how the home lane answers the same case.
    fn connect(&self) -> bool {
        let vault = self.inner.vault.as_ref();
        let url = load_credential(ID, vault, KEY_URL)
            .ok()
            .flatten()
            .unwrap_or_default();
        let username = load_credential(ID, vault, KEY_USERNAME)
            .ok()
            .flatten()
            .unwrap_or_default();
        let password = load_credential(ID, vault, KEY_PASSWORD)
            .ok()
            .flatten()
            .unwrap_or_default();
        let site = load_credential(ID, vault, KEY_SITE)
            .ok()
            .flatten()
            .filter(|site| !site.is_empty())
            .unwrap_or_else(|| SITE_DEFAULT.to_string());
        let verify_ssl = load_credential(ID, vault, KEY_VERIFY_SSL)
            .ok()
            .flatten()
            .is_some_and(|flag| flag == "1");

        let row = load_credential(ID, vault, KEY_SESSION).ok().flatten();
        let session = row.as_deref().and_then(|row| {
            serde_json::from_str::<UniFiSession>(row)
                .map_err(|error| {
                    // v1 would raise out of `connect` on a row it cannot read and the
                    // discovery loop would skip the capability; v2 keeps the setup and signs
                    // in again, since the five keys are all it needs.
                    laravel::report(laravel::Error::msg(format!(
                        "[ubiquiti] stored session unreadable: {error}"
                    )));
                })
                .ok()
        });
        self.inner.sessions.write(session);

        set_config(
            &self.inner,
            UniFiConfig {
                url: url.clone(),
                username: username.clone(),
                password: password.clone(),
                site,
                verify_ssl,
            },
        );
        let connected = !url.is_empty() && !username.is_empty() && !password.is_empty();
        self.inner.common.set_connected(connected);
        connected
    }

    /// v1 `disconnect` (`capability.py:140-146`): the setup goes, the console session
    /// stays, so setting up the same console and account again needs no new sign-in.
    fn disconnect(&self) {
        self.inner.common.set_connected(false);
        delete_credentials(ID, self.inner.vault.as_ref(), &[KEY_SESSION.to_string()]);
    }

    /// v1 `ingest` (`capability.py:149-153`): nothing is read in the background — a
    /// sign-in may wait on the user's 2FA code.
    fn ingest(&self) -> Vec<Value> {
        Vec::new()
    }

    fn understand(&self, items: &[Value]) -> Vec<Value> {
        items.to_vec()
    }

    /// v1 `_do_monitor` (`capability.py:155-159`) is empty for the same reason.
    fn do_monitor(&self) {}

    /// v1 `get_tools` (`capability.py:266-322`).
    fn get_tools(&self) -> Vec<ToolHandler> {
        tool_specs()
            .into_iter()
            .map(|tool| {
                let inner = Arc::clone(&self.inner);
                let run = tool.run;
                ToolHandler {
                    name: tool.name.to_string(),
                    handler: Arc::new(move |params, _telemetry, _kwargs| run(&inner, params)),
                    parameters: tool.parameters.clone(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::ports::{HttpReply, HttpRequest, NoCode, TransportError};
    use crate::vault::VaultError;
    use std::path::Path;
    use std::sync::Mutex;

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

    /// The console answers every call with an empty 200, and keeps what it was asked
    /// for: the sign-in body and the body of the tool under test.
    #[derive(Default)]
    struct Recording {
        seen: Mutex<Vec<HttpRequest>>,
    }

    impl HttpFetch for Recording {
        fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError> {
            self.seen.lock().unwrap().push(request.clone());
            Ok(HttpReply::ok_json(200, Value::Object(Map::new())))
        }
    }

    fn capability() -> (Arc<Recording>, UbiquitiCapability) {
        let http = Arc::new(Recording::default());
        let cap = UbiquitiCapability::new(
            Arc::clone(&http) as Arc<dyn HttpFetch>,
            Arc::new(NoCode),
            Arc::new(NullStore),
            Arc::new(NullManifests),
        );
        (http, cap)
    }

    fn credentials(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect()
    }

    fn run(cap: &UbiquitiCapability, name: &str, params: &Map<String, Value>) -> Value {
        let tool = tool_specs()
            .into_iter()
            .find(|tool| tool.name == name)
            .unwrap_or_else(|| panic!("no {name} tool"));
        (tool.run)(&cap.inner, params)
    }

    #[test]
    fn setup_needs_url_username_and_password_and_probes_nothing() {
        let (_http, cap) = capability();
        let missing = cap
            .configure(&credentials(&[("username", Value::String("dylan".into()))]))
            .err()
            .map(|error| error.message);
        assert_eq!(missing.as_deref(), Some("UniFi Controller URL is required"));

        let partial = cap
            .configure(&credentials(&[
                ("url", Value::String("https://grck.lan:8443".into())),
                ("username", Value::String("dylan".into())),
            ]))
            .err()
            .map(|error| error.message);
        assert_eq!(
            partial.as_deref(),
            Some("Username and Password are required")
        );

        let setup = cap.configure(&credentials(&[
            ("url", Value::String("https://grck.lan:8443/".into())),
            ("username", Value::String("dylan".into())),
            ("password", Value::String("hunter2".into())),
        ]));
        assert!(setup.is_ok());
        assert!(cap.is_connected());
        // v1 `url.rstrip("/")` (`capability.py:92`) and the site default (`:97`).
        assert_eq!(config_of(&cap.inner).url, "https://grck.lan:8443");
        assert_eq!(config_of(&cap.inner).site(), SITE_DEFAULT);
    }

    #[test]
    fn verify_ssl_is_off_unless_the_console_is_told_otherwise() {
        assert!(!verify_ssl_from(None));
        assert!(verify_ssl_from(Some(&Value::String("yes".into()))));
        assert!(!verify_ssl_from(Some(&Value::String("no".into()))));
        assert!(!verify_ssl_from(Some(&Value::String("0".into()))));
        assert!(verify_ssl_from(Some(&Value::Bool(true))));
        assert!(!verify_ssl_from(Some(&Value::Null)));
    }

    #[test]
    fn a_tool_while_down_names_the_console_as_down() {
        let (_http, cap) = capability();
        let body = run(&cap, "list_devices", &Map::new());
        assert_eq!(body["error"], DOWN);
    }

    #[test]
    fn mac_and_command_are_required_before_the_console_is_called() {
        let (http, cap) = capability();
        cap.inner.common.set_connected(true);
        let body = run(
            &cap,
            "control_client",
            &credentials(&[("mac", Value::String("aa:bb:cc:dd:ee:ff".into()))]),
        );
        assert_eq!(body["error"], "command is required for control_client");
        assert!(http.seen.lock().unwrap().is_empty());
        cap.inner.common.set_connected(false);
    }

    #[test]
    fn the_guest_tool_sends_the_console_keys_not_the_model_s() {
        let (http, cap) = capability();
        cap.inner.common.set_connected(true);
        let body = run(
            &cap,
            "authorize_guest",
            &credentials(&[
                ("mac", Value::String("aa:bb:cc:dd:ee:ff".into())),
                ("up_kbps", Value::from(500)),
                ("quota_mb", Value::Null),
            ]),
        );
        assert_eq!(body["status"], "ok");

        let seen = http.seen.lock().unwrap();
        let sent = seen
            .iter()
            .find(|request| request.url.ends_with("/cmd/stamgr"))
            .expect("a stamgr call");
        assert!(!sent.verify_ssl);
        let payload = sent.json.clone().unwrap_or(Value::Null);
        assert_eq!(payload["cmd"], "authorize-guest");
        assert_eq!(payload["mac"], "aa:bb:cc:dd:ee:ff");
        assert_eq!(payload["minutes"], 60);
        assert_eq!(payload["up"], 500);
        assert!(payload.get("bytes").is_none());
        assert!(payload.get("quota_mb").is_none());
    }
}
