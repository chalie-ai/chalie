//! Home Assistant — v1 `capabilities/home_capability/` (4 files, 560 lines at tip).
//!
//! v1 splits it three ways: `capability.py` (240) owns identity, credentials and
//! the six tools; `ha_rest_handler.py` (153) owns the REST calls;
//! `ha_ws_handler.py` (167) owns the live subscription and its reconnect ladder.
//! The Rust shape keeps that split: [`HomeCapability`] is the
//! `agent::capability::AbstractCapability`, [`HomeRest`] is the REST body (one
//! `call` for every verb, so `raise_for_status` exists once, at
//! `ha_rest_handler.py:37,55`), and the WebSocket half is the [`HomeEvents`] seam —
//! v1's `_run_loop`/`_connect_and_listen` (`ha_ws_handler.py:90-148`) is a thread
//! owner, not capability logic.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::agent::capability::{
    AbstractCapability, CapabilityConfigError, ConnectionState, CredentialStore, ManifestCache,
    ManifestSource, ToolHandler,
};

use super::base::CapabilityCommon;
use super::ports::{HomeEvents, HttpFetch, HttpRequest, Method, TransportError, TransportKind};

/// v1 `_MANIFEST_PATH` (`capability.py:15`).
pub const MANIFEST: &str = "home_capability/manifest.yaml";
/// v1 `_K_URL`, `_K_TOKEN`, `_K_VERIFY_SSL` (`capability.py:17-19`).
pub const KEY_URL: &str = "home:url";
pub const KEY_TOKEN: &str = "home:token";
pub const KEY_VERIFY_SSL: &str = "home:verify_ssl";
/// v1 `WsMessage(type="home_state_changed", …)` (`capability.py:36-42`).
pub const EVENT_STATE_CHANGED: &str = "home_state_changed";
/// v1 `_TIMEOUT` (`ha_rest_handler.py:14`).
pub const REST_TIMEOUT: Duration = Duration::from_secs(15);

/// v1 bridges an HA state change straight to the browser through the WS facade
/// (`capability.py:31-42`); `agent::mesh::Broadcaster` (`agent/mesh.rs:595-609`) is
/// turn signals only, so the capability asks for its own emission — row 36 of
/// `rust/plan/agent-style-forks.md`, owner: the broadcasting pass.
pub trait HomeStateBridge: Send + Sync {
    fn state_changed(
        &self,
        entity_id: &str,
        state: Option<&Value>,
        attributes: &Map<String, Value>,
    );
}

/// v1 `self._url`, `self._token`, `self._verify_ssl` (`capability.py:27-29`), set by
/// `configure` (`:72-74`) and re-read from the vault by `connect` (`:85-87`).
#[derive(Clone, Debug, Default)]
struct HomeConfig {
    url: String,
    token: String,
    verify_ssl: bool,
}

impl HomeConfig {
    /// v1 `url.rstrip('/')` at every call site (`ha_rest_handler.py:32,49`).
    fn base(&self) -> String {
        self.url.trim_end_matches('/').to_string()
    }

    /// v1 `_headers` (`ha_rest_handler.py:26-27`).
    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }
}

/// The REST body — v1 `ha_rest_handler.py`.
pub struct HomeRest {
    http: Arc<dyn HttpFetch>,
    config: Arc<RwLock<HomeConfig>>,
}

impl HomeRest {
    fn new(http: Arc<dyn HttpFetch>, config: Arc<RwLock<HomeConfig>>) -> Self {
        Self { http, config }
    }

    fn config(&self) -> HomeConfig {
        match self.config.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// v1 `_get`/`_post` (`ha_rest_handler.py:30-56`): both end in
    /// `raise_for_status()`, so one place turns a non-2xx into an error, and the
    /// v1 `verify=verify_ssl` argument is the request's `verify_ssl`.
    fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, TransportError> {
        let config = self.config();
        let mut request =
            HttpRequest::new(method, format!("{}{path}", config.base()), REST_TIMEOUT);
        request = request
            .with_header("Authorization", &config.auth())
            .with_header("Content-Type", "application/json");
        request.verify_ssl = config.verify_ssl;
        request.json = Some(body.unwrap_or(Value::Object(Map::new())));
        let reply = self.http.send(&request)?;
        if !reply.ok() {
            return Err(TransportError::new(
                TransportKind::Other,
                format!("HTTP {} from {path}", reply.status),
            ));
        }
        Ok(reply.payload())
    }

    /// v1 `probe` (`ha_rest_handler.py:59-60`).
    pub fn probe(&self) -> Result<Value, TransportError> {
        self.call(Method::Get, "/api/", None)
    }

    /// v1 `list_devices` (`ha_rest_handler.py:63-97`): an optional domain prefix, an
    /// optional area name resolved through the area registry — where a missing
    /// registry is a debug log and an unfiltered answer, not a failure (`:84-85`) —
    /// then the shape and the `devices`/`count`/`total` triple.
    pub fn list_devices(&self, domain: Option<&str>, area: Option<&str>, limit: usize) -> Value {
        let states = match self.call(Method::Get, "/api/states", None) {
            Ok(Value::Array(states)) => states,
            Ok(_) => Vec::new(),
            Err(error) => return error_body(&error),
        };
        let scoped: Vec<Value> = match domain {
            Some(domain) if !domain.is_empty() => states
                .iter()
                .filter(|state| {
                    entity_id(state).is_some_and(|id| id.starts_with(&format!("{domain}.")))
                })
                .cloned()
                .collect(),
            _ => states.clone(),
        };

        let mut scoped = scoped;
        if let Some(area) = area.filter(|area| !area.is_empty()) {
            let areas = self.call(Method::Get, "/api/config/area_registry/list", None);
            if let Ok(Value::Array(areas)) = areas {
                let wanted: Vec<String> = areas
                    .iter()
                    .filter_map(|entry| {
                        let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
                        let id = entry.get("area_id").and_then(Value::as_str)?;
                        name.to_lowercase()
                            .contains(&area.to_lowercase())
                            .then(|| id.to_string())
                    })
                    .collect();
                if !wanted.is_empty() {
                    scoped.retain(|state| {
                        state
                            .get("attributes")
                            .and_then(|attributes| attributes.get("area_id"))
                            .and_then(Value::as_str)
                            .is_some_and(|id| wanted.iter().any(|wanted| wanted == id))
                    });
                }
            }
        }

        let total = scoped.len();
        let devices: Vec<Value> = scoped
            .iter()
            .take(limit)
            .map(|state| {
                let id = entity_id(state).unwrap_or("").to_string();
                Value::Object(Map::from_iter([
                    ("entity_id".to_string(), Value::String(id.clone())),
                    (
                        "state".to_string(),
                        state.get("state").cloned().unwrap_or(Value::Null),
                    ),
                    (
                        "friendly_name".to_string(),
                        state
                            .get("attributes")
                            .and_then(|attributes| attributes.get("friendly_name"))
                            .cloned()
                            .unwrap_or(Value::String(id.clone())),
                    ),
                    ("domain".to_string(), Value::String(domain_of(&id))),
                ]))
            })
            .collect();
        Value::Object(Map::from_iter([
            ("devices".to_string(), Value::Array(devices)),
            ("count".to_string(), Value::from(total.min(limit))),
            ("total".to_string(), Value::from(total)),
        ]))
    }

    /// v1 `get_state` (`ha_rest_handler.py:100-109`).
    pub fn get_state(&self, entity_id: &str) -> Value {
        match self.call(Method::Get, &format!("/api/states/{entity_id}"), None) {
            Ok(data) => Value::Object(Map::from_iter([
                (
                    "entity_id".to_string(),
                    data.get("entity_id")
                        .cloned()
                        .unwrap_or(Value::String(entity_id.to_string())),
                ),
                (
                    "state".to_string(),
                    data.get("state").cloned().unwrap_or(Value::Null),
                ),
                (
                    "attributes".to_string(),
                    data.get("attributes")
                        .cloned()
                        .unwrap_or(Value::Object(Map::new())),
                ),
                (
                    "last_changed".to_string(),
                    data.get("last_changed").cloned().unwrap_or(Value::Null),
                ),
                (
                    "last_updated".to_string(),
                    data.get("last_updated").cloned().unwrap_or(Value::Null),
                ),
            ])),
            Err(error) => error_body(&error),
        }
    }

    /// v1 `control` (`ha_rest_handler.py:112-126`): the domain is the entity's
    /// prefix, and `service_data` is merged into the body beside `entity_id`.
    pub fn control(&self, entity_id: &str, service: &str, service_data: Option<&Value>) -> Value {
        let domain = domain_of(entity_id);
        let mut body = Map::new();
        if let Some(Value::Object(extra)) = service_data {
            body.extend(extra.clone());
        }
        body.insert(
            "entity_id".to_string(),
            Value::String(entity_id.to_string()),
        );
        match self.call(
            Method::Post,
            &format!("/api/services/{domain}/{service}"),
            Some(Value::Object(body)),
        ) {
            Ok(_) => Value::Object(Map::from_iter([
                ("status".to_string(), Value::String("ok".to_string())),
                (
                    "entity_id".to_string(),
                    Value::String(entity_id.to_string()),
                ),
                (
                    "service".to_string(),
                    Value::String(format!("{domain}.{service}")),
                ),
            ])),
            Err(error) => error_body(&error),
        }
    }

    /// v1 `list_automations` (`ha_rest_handler.py:129-142`).
    pub fn list_automations(&self) -> Value {
        let states = match self.call(Method::Get, "/api/states", None) {
            Ok(Value::Array(states)) => states,
            Ok(_) => Vec::new(),
            Err(error) => return error_body(&error),
        };
        let automations: Vec<Value> = states
            .iter()
            .filter(|state| entity_id(state).is_some_and(|id| id.starts_with("automation.")))
            .map(|state| {
                let id = entity_id(state).unwrap_or("").to_string();
                Value::Object(Map::from_iter([
                    ("entity_id".to_string(), Value::String(id.clone())),
                    (
                        "state".to_string(),
                        state.get("state").cloned().unwrap_or(Value::Null),
                    ),
                    (
                        "friendly_name".to_string(),
                        state
                            .get("attributes")
                            .and_then(|attributes| attributes.get("friendly_name"))
                            .cloned()
                            .unwrap_or(Value::String(id)),
                    ),
                    (
                        "last_triggered".to_string(),
                        state
                            .get("attributes")
                            .and_then(|attributes| attributes.get("last_triggered"))
                            .cloned()
                            .unwrap_or(Value::Null),
                    ),
                ]))
            })
            .collect();
        Value::Object(Map::from_iter([
            ("automations".to_string(), Value::Array(automations.clone())),
            ("count".to_string(), Value::from(automations.len())),
        ]))
    }

    /// v1 `trigger_automation` (`ha_rest_handler.py:145-153`).
    pub fn trigger_automation(&self, automation_id: &str) -> Value {
        let body = Map::from_iter([(
            "entity_id".to_string(),
            Value::String(automation_id.to_string()),
        )]);
        match self.call(
            Method::Post,
            "/api/services/automation/trigger",
            Some(Value::Object(body)),
        ) {
            Ok(_) => Value::Object(Map::from_iter([
                ("status".to_string(), Value::String("ok".to_string())),
                (
                    "automation_id".to_string(),
                    Value::String(automation_id.to_string()),
                ),
                ("action".to_string(), Value::String("triggered".to_string())),
            ])),
            Err(error) => error_body(&error),
        }
    }
}

/// v1 lets the exception reach the handler, whose caller turns it into a log line;
/// the tool body is an `error` key, which is what every v1 handler returns.
fn error_body(error: &TransportError) -> Value {
    let mut body = Map::new();
    body.insert("error".to_string(), Value::String(error.message.clone()));
    Value::Object(body)
}

fn entity_id(state: &Value) -> Option<&str> {
    state.get("entity_id").and_then(Value::as_str)
}

/// v1 `entity_id.split('.')[0]` (`ha_rest_handler.py:93,120`).
fn domain_of(entity_id: &str) -> String {
    entity_id.split('.').next().unwrap_or(entity_id).to_string()
}

/// v1 `verify_ssl` arriving as a string from the dashboard and being read as a
/// string is false only for `0`/`false`/`no` (`capability.py:60-61`).
fn verify_ssl_from(value: Option<&Value>) -> bool {
    match value {
        None => true,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => !matches!(text.to_lowercase().as_str(), "0" | "false" | "no"),
        Some(_) => true,
    }
}

/// v1's truthiness on `credentials.get("url")` (`capability.py:52-57`): a missing
/// key, a non-string, and an empty string all mean "not given".
fn given(credentials: &Map<String, Value>, key: &str) -> String {
    credentials
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

pub struct HomeCapability {
    inner: Arc<HomeInner>,
}

struct HomeInner {
    common: CapabilityCommon,
    rest: HomeRest,
    events: Arc<dyn HomeEvents>,
    bridge: Arc<dyn HomeStateBridge>,
    config: Arc<RwLock<HomeConfig>>,
    vault: Arc<dyn CredentialStore>,
}

impl HomeInner {
    /// v1 assigns `self._url/_token/_verify_ssl` from `configure` (`capability.py:72-74`)
    /// and again from the vault in `connect` (`:85-87`); the lock is the Rust form of
    /// that plain attribute.
    fn set_config(&self, url: &str, token: &str, verify_ssl: bool) {
        let mut guard = match self.config.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.url = url.to_string();
        guard.token = token.to_string();
        guard.verify_ssl = verify_ssl;
    }
}

impl HomeCapability {
    pub fn new(
        http: Arc<dyn HttpFetch>,
        events: Arc<dyn HomeEvents>,
        bridge: Arc<dyn HomeStateBridge>,
        credentials: Arc<dyn CredentialStore>,
        manifests: Arc<dyn ManifestSource>,
    ) -> Self {
        let config = Arc::new(RwLock::new(HomeConfig {
            verify_ssl: true,
            ..Default::default()
        }));
        let common = CapabilityCommon::new(MANIFEST, Arc::clone(&credentials), manifests);
        let rest = HomeRest::new(Arc::clone(&http), Arc::clone(&config));
        Self {
            inner: Arc::new(HomeInner {
                common,
                rest,
                events,
                bridge,
                config,
                vault: credentials,
            }),
        }
    }

    /// v1 `_on_ha_event` (`capability.py:31-42`): the capability owns the framing,
    /// the WS handler never touches the frontend. Drained rather than pushed, so
    /// the subscription thread does not enter the capability.
    fn bridge_events(inner: &HomeInner) {
        for event in inner.events.drain() {
            let entity = event.get("entity_id").and_then(Value::as_str).unwrap_or("");
            let attributes = event
                .get("attributes")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            inner
                .bridge
                .state_changed(entity, event.get("state"), &attributes);
        }
    }
}

/// v1 `_require_connection`'s body (`capability.py:132`); every other package has
/// the same line in its own words (`imessage_capability/capability.py:35`).
const DOWN: &str = "Home capability not connected. Configure it in the Brain dashboard.";

fn guard(inner: &HomeInner) -> Option<Value> {
    (!inner.common.connected()).then(|| {
        let mut body = Map::new();
        body.insert("error".to_string(), Value::String(DOWN.to_string()));
        Value::Object(body)
    })
}

/// v1's `"entity_id is required"` / `"entity_id and service are required"` bodies
/// (`capability.py:152,162,180`).
fn missing(fields: &[&str]) -> Value {
    let mut body = Map::new();
    body.insert(
        "error".to_string(),
        Value::String(format!("{} are required", fields.join(" and "))),
    );
    Value::Object(body)
}

fn config_of(inner: &HomeInner) -> HomeConfig {
    match inner.config.read() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

type ToolFn = fn(&Arc<HomeInner>, &Map<String, Value>) -> Value;

/// v1's tool dicts (`capability.py:196-240`): `name`, `description`, `parameters`,
/// `handler`, `timeout`. W1's `ToolHandler` (`agent/capability.rs:29-33`) keeps only
/// the three the dispatch path reads, so the display text and the timeout ride on
/// this table — row 35 of `rust/plan/agent-style-forks.md`.
pub struct HomeTool {
    pub name: &'static str,
    /// v1 card text and the v1 tool timeout; the wave that renders the capability card and
    /// runs a tool with its timeout reads them. Until then nothing does.
    #[allow(dead_code)]
    pub description: &'static str,
    #[allow(dead_code)]
    pub timeout_seconds: u64,
    pub parameters: Map<String, Value>,
    run: ToolFn,
}

/// v1 `_tool_list_devices` (`capability.py:135-144`).
fn tool_list_devices(inner: &Arc<HomeInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    inner.rest.list_devices(
        params.get("domain").and_then(Value::as_str),
        params.get("area").and_then(Value::as_str),
        params
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(50, |limit| limit as usize),
    )
}

/// v1 `_tool_get_state` (`capability.py:146-153`).
fn tool_get_state(inner: &Arc<HomeInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    match params.get("entity_id").and_then(Value::as_str) {
        None => missing(&["entity_id"]),
        Some(entity_id) => inner.rest.get_state(entity_id),
    }
}

/// v1 `_tool_control` (`capability.py:155-166`).
fn tool_control(inner: &Arc<HomeInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    match (
        params.get("entity_id").and_then(Value::as_str),
        params.get("service").and_then(Value::as_str),
    ) {
        (Some(entity_id), Some(service)) => {
            inner
                .rest
                .control(entity_id, service, params.get("service_data"))
        }
        _ => missing(&["entity_id", "service"]),
    }
}

/// v1 `_tool_list_automations` (`capability.py:168-172`).
fn tool_list_automations(inner: &Arc<HomeInner>, _params: &Map<String, Value>) -> Value {
    match guard(inner) {
        Some(down) => down,
        None => inner.rest.list_automations(),
    }
}

/// v1 `_tool_trigger_automation` (`capability.py:174-181`).
fn tool_trigger_automation(inner: &Arc<HomeInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    match params.get("automation_id").and_then(Value::as_str) {
        None => missing(&["automation_id"]),
        Some(automation_id) => inner.rest.trigger_automation(automation_id),
    }
}

/// v1 `_tool_subscribe_events` (`capability.py:183-194`): the http(s) base becomes
/// ws(s), `/api/websocket` is appended, and the WS handler is started before the
/// subscription is sent.
fn tool_subscribe_events(inner: &Arc<HomeInner>, params: &Map<String, Value>) -> Value {
    if let Some(down) = guard(inner) {
        return down;
    }
    let Some(entity_id) = params.get("entity_id").and_then(Value::as_str) else {
        return missing(&["entity_id"]);
    };
    let config = config_of(inner);
    let ws_url = format!(
        "{}/api/websocket",
        config
            .base()
            .replace("http://", "ws://")
            .replace("https://", "wss://")
    );
    inner.events.start(&ws_url, &config.token);
    let status = if inner.events.subscribe(entity_id) {
        "subscribed"
    } else {
        "error"
    };
    Value::Object(Map::from_iter([
        ("status".to_string(), Value::String(status.to_string())),
        (
            "entity_id".to_string(),
            Value::String(entity_id.to_string()),
        ),
    ]))
}

fn parameters(schema: &[(&str, &str)]) -> Map<String, Value> {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, description) in schema {
        let mut property = Map::new();
        property.insert("type".to_string(), Value::String("string".to_string()));
        property.insert(
            "description".to_string(),
            Value::String((*description).to_string()),
        );
        properties.insert((*name).to_string(), Value::Object(property));
        required.push(Value::String((*name).to_string()));
    }
    let mut schema = Map::new();
    schema.insert("type".to_string(), Value::String("object".to_string()));
    schema.insert("properties".to_string(), Value::Object(properties));
    if !required.is_empty() {
        schema.insert("required".to_string(), Value::Array(required));
    }
    schema
}

/// The six v1 tools, in v1's declaration order.
pub fn tool_specs() -> Vec<HomeTool> {
    vec![
        HomeTool {
            name: "list_devices",
            description: "List smart home entities, optionally filtered by domain or area.",
            timeout_seconds: 30,
            parameters: Map::new(),
            run: tool_list_devices,
        },
        HomeTool {
            name: "get_state",
            description: "Get the current state and attributes of a single entity.",
            timeout_seconds: 15,
            parameters: parameters(&[("entity_id", "Entity id, e.g. light.living_room")]),
            run: tool_get_state,
        },
        HomeTool {
            name: "control",
            description: "Call a service on an entity (e.g. turn_on, turn_off).",
            timeout_seconds: 15,
            parameters: parameters(&[
                ("entity_id", "Entity id to act on"),
                ("service", "Service name, e.g. turn_on"),
            ]),
            run: tool_control,
        },
        HomeTool {
            name: "list_automations",
            description: "List all automation entities with their enabled state.",
            timeout_seconds: 30,
            parameters: Map::new(),
            run: tool_list_automations,
        },
        HomeTool {
            name: "trigger_automation",
            description: "Manually trigger an automation by automation_id.",
            timeout_seconds: 15,
            parameters: parameters(&[("automation_id", "Automation entity id to trigger")]),
            run: tool_trigger_automation,
        },
        HomeTool {
            name: "subscribe_events",
            description: "Subscribe to real-time state_changed events for an entity.",
            timeout_seconds: 15,
            parameters: parameters(&[("entity_id", "Entity id to watch")]),
            run: tool_subscribe_events,
        },
    ]
}

impl AbstractCapability for HomeCapability {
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
        "home".to_string()
    }

    /// v1 `configure` (`capability.py:51-75`): validate, probe, persist, connect.
    /// The `ValueError`s become `CapabilityConfigError` (`agent/capability.rs:270-281`).
    fn configure(&self, credentials: &Map<String, Value>) -> Result<(), CapabilityConfigError> {
        let url = given(credentials, "url").trim_end_matches('/').to_string();
        let token = given(credentials, "token");
        if url.is_empty() {
            return Err(CapabilityConfigError::new(
                "Home Assistant URL is required".to_string(),
            ));
        }
        if token.is_empty() {
            return Err(CapabilityConfigError::new(
                "Long-Lived Access Token is required".to_string(),
            ));
        }
        let verify_ssl = verify_ssl_from(credentials.get("verify_ssl"));
        self.inner.set_config(&url, &token, verify_ssl);

        if let Err(error) = self.inner.rest.probe() {
            return Err(CapabilityConfigError::new(format!(
                "[home] Connection probe failed: {error}"
            )));
        }

        self.store_credential(self.inner.vault.as_ref(), KEY_URL, &url)?;
        self.store_credential(self.inner.vault.as_ref(), KEY_TOKEN, &token)?;
        self.store_credential(
            self.inner.vault.as_ref(),
            KEY_VERIFY_SSL,
            if verify_ssl { "1" } else { "0" },
        )?;
        self.connect();
        Ok(())
    }

    /// v1 `connect` (`capability.py:77-95`): read the three keys, probe, record the
    /// outcome without raising. A locked vault is not an absent token, so the
    /// `else` branch below leaves the cached config alone and simply reports down.
    fn connect(&self) -> bool {
        let url = self.load_credential(self.inner.vault.as_ref(), KEY_URL);
        let token = self.load_credential(self.inner.vault.as_ref(), KEY_TOKEN);
        let verify = self.load_credential(self.inner.vault.as_ref(), KEY_VERIFY_SSL);
        let loaded = match (url, token) {
            (Ok(Some(url)), Ok(Some(token))) if !url.is_empty() && !token.is_empty() => Some((
                url,
                token,
                verify
                    .ok()
                    .flatten()
                    .map(|flag| flag != "0")
                    .unwrap_or(true),
            )),
            _ => None,
        };
        let Some((url, token, verify_ssl)) = loaded else {
            self.inner.common.set_connected(false);
            return false;
        };
        self.inner.set_config(&url, &token, verify_ssl);

        match self.inner.rest.probe() {
            Ok(_) => {
                self.inner.common.set_connected(true);
                true
            }
            Err(error) => {
                laravel::report(laravel::Error::msg(format!(
                    "[home] connect probe failed: {error}"
                )));
                self.inner.common.set_connected(false);
                false
            }
        }
    }

    /// v1 `disconnect` (`capability.py:97-102`).
    fn disconnect(&self) {
        self.inner.common.set_connected(false);
        self.inner.events.stop();
        self.delete_credentials(self.inner.vault.as_ref(), &[]);
    }

    /// v1 `ingest` (`capability.py:106-115`): the device list, capped at 200, and a
    /// failed read is a warning plus an empty batch.
    fn ingest(&self) -> Vec<Value> {
        if !self.is_connected() {
            return Vec::new();
        }
        match self
            .inner
            .rest
            .list_devices(None, None, 200)
            .get("devices")
            .cloned()
        {
            Some(Value::Array(devices)) => devices,
            _ => Vec::new(),
        }
    }

    /// v1 `understand` (`capability.py:117-118`): a device row is already the fact.
    fn understand(&self, items: &[Value]) -> Vec<Value> {
        items.to_vec()
    }

    /// v1 `_do_monitor` (`capability.py:120-125`) does nothing because the WS handler
    /// polls itself; the part that *is* the capability's is bridging whatever the
    /// handler collected, which is what `bridge_events` does (`capability.py:31-42`).
    fn do_monitor(&self) {
        HomeCapability::bridge_events(&self.inner);
    }

    /// v1 `get_tools` (`capability.py:196-240`).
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
    use crate::capabilities::ports::{HomeEvents, HttpReply};
    use crate::vault::VaultError;
    use std::collections::VecDeque;
    use std::sync::Mutex;
    #[derive(Default)]
    struct FakeHttp {
        replies: Mutex<VecDeque<Result<HttpReply, TransportError>>>,
        seen: Mutex<Vec<String>>,
    }

    impl HttpFetch for FakeHttp {
        fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError> {
            self.seen.lock().unwrap().push(request.url.clone());
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Ok(HttpReply::ok_json(200, Value::Array(Vec::new()))))
        }
    }

    struct IdleEvents;
    impl HomeEvents for IdleEvents {
        fn start(&self, _ws_url: &str, _token: &str) {}
        fn stop(&self) {}
        fn is_alive(&self) -> bool {
            false
        }
        fn subscribe(&self, _entity_id: &str) -> bool {
            true
        }
        fn unsubscribe(&self, _entity_id: &str) {}
        fn drain(&self) -> Vec<Value> {
            Vec::new()
        }
    }

    struct SilentBridge;
    impl HomeStateBridge for SilentBridge {
        fn state_changed(
            &self,
            _entity_id: &str,
            _state: Option<&Value>,
            _attributes: &Map<String, Value>,
        ) {
        }
    }

    #[derive(Default)]
    struct PlainVault;
    impl CredentialStore for PlainVault {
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

    struct NoManifests;
    impl ManifestSource for NoManifests {
        fn read(&self, _: &std::path::Path) -> Result<Value, std::io::Error> {
            Err(std::io::Error::other("none"))
        }
    }

    fn capability(http: Arc<FakeHttp>) -> HomeCapability {
        HomeCapability::new(
            http,
            Arc::new(IdleEvents),
            Arc::new(SilentBridge),
            Arc::new(PlainVault),
            Arc::new(NoManifests),
        )
    }

    #[test]
    fn configure_needs_a_url_and_a_token_before_it_probes() {
        let http = Arc::new(FakeHttp::default());
        let cap = capability(Arc::clone(&http));
        let missing_url = cap.configure(&Map::new()).err().map(|error| error.message);
        assert_eq!(
            missing_url.as_deref(),
            Some("Home Assistant URL is required")
        );
        let mut credentials = Map::new();
        credentials.insert(
            "url".to_string(),
            Value::String("http://ha.local:8123/".to_string()),
        );
        let missing_token = cap.configure(&credentials).err().map(|error| error.message);
        assert_eq!(
            missing_token.as_deref(),
            Some("Long-Lived Access Token is required")
        );
        assert!(http.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn a_failing_probe_is_a_config_error_not_a_panic() {
        let http = Arc::new(FakeHttp {
            replies: Mutex::new(VecDeque::from(vec![Err(TransportError::new(
                TransportKind::Tls,
                "bad certificate",
            ))])),
            seen: Mutex::new(Vec::new()),
        });
        let cap = capability(http);
        let mut credentials = Map::new();
        credentials.insert(
            "url".to_string(),
            Value::String("https://ha.local".to_string()),
        );
        credentials.insert("token".to_string(), Value::String("abc".to_string()));
        let error = cap
            .configure(&credentials)
            .err()
            .map(|error| error.message)
            .unwrap_or_default();
        assert!(
            error.starts_with("[home] Connection probe failed:"),
            "{error}"
        );
        assert!(!cap.is_connected());
    }

    #[test]
    fn an_http_error_becomes_an_error_body_not_a_panic() {
        let http = Arc::new(FakeHttp {
            replies: Mutex::new(VecDeque::from(vec![Ok(HttpReply::ok_json(
                401,
                Value::Null,
            ))])),
            seen: Mutex::new(Vec::new()),
        });
        let cap = capability(http);
        cap.inner.set_config("http://ha.local", "t", true);
        cap.connection_state().set_connected(true);
        let body = tool_get_state(
            &cap.inner,
            &Map::from_iter([(
                "entity_id".to_string(),
                Value::String("light.kitchen".to_string()),
            )]),
        );
        assert_eq!(body["error"], "HTTP 401 from /api/states/light.kitchen");
    }

    #[test]
    fn a_missing_parameter_is_named_back() {
        let http = Arc::new(FakeHttp::default());
        let cap = capability(http);
        cap.inner.set_config("http://ha.local", "t", true);
        cap.connection_state().set_connected(true);
        let body = tool_control(&cap.inner, &Map::new());
        assert_eq!(body["error"], "entity_id and service are required");
    }

    #[test]
    fn a_down_capability_never_reaches_the_wire() {
        let http = Arc::new(FakeHttp::default());
        let cap = capability(Arc::clone(&http));
        cap.connection_state().set_connected(false);
        let body = tool_list_automations(&cap.inner, &Map::new());
        assert_eq!(body["error"], DOWN);
        assert!(http.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn states_are_shaped_and_capped_as_v1_shapes_them() {
        let states: Vec<Value> = (0..60)
            .map(|index| {
                Value::Object(Map::from_iter([
                    (
                        "entity_id".to_string(),
                        Value::String(format!("light.l{index}")),
                    ),
                    ("state".to_string(), Value::String("on".to_string())),
                ]))
            })
            .collect();
        let http = Arc::new(FakeHttp {
            replies: Mutex::new(VecDeque::from(vec![Ok(HttpReply::ok_json(
                200,
                Value::Array(states),
            ))])),
            seen: Mutex::new(Vec::new()),
        });
        let cap = capability(http);
        cap.inner.set_config("http://ha.local/", "t", true);
        let body = cap.inner.rest.list_devices(Some("light"), None, 50);
        assert_eq!(body["total"], 60);
        assert_eq!(body["count"], 50);
        assert_eq!(body["devices"].as_array().map(Vec::len), Some(50));
        assert_eq!(body["devices"][0]["domain"], "light");
        assert_eq!(body["devices"][0]["friendly_name"], "light.l0");
    }

    #[test]
    fn the_tool_table_is_the_v1_six_in_order() {
        let names: Vec<&str> = tool_specs().into_iter().map(|tool| tool.name).collect();
        assert_eq!(
            names,
            [
                "list_devices",
                "get_state",
                "control",
                "list_automations",
                "trigger_automation",
                "subscribe_events"
            ]
        );
    }
}
