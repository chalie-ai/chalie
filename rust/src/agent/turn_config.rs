// v1: backend/services/processor_config.py (62 lines) + the channel/config-type
// enums it reads (configs/enums/channels.py, configs/enums/config_type.py).
//
// This is the per-turn immutable shape the step loop reads on every step. The
// 14 concrete channel configs (configs/channels/*.py, 14 `system_prompt`
// overrides of which only `artifact.py:41` composes — decision 63's table) are
// NOT here: they are the channels pass. What lands now is the base struct the
// loop drives and the one seam that resolves a config by type.

use serde_json::Value;

/// v1 `configs/enums/channels.py:_DELEGATE_PREFIX`.
pub const DELEGATE_PREFIX: &str = "delegate:";

/// v1 `configs/enums/channels.py:Channel.USER` — the person's own chat channel.
pub const CHANNEL_USER: &str = "user";

/// v1 `configs/enums/channels.py:delegate_type` — the delegate name a
/// `delegate:<name>` channel carries, `None` for every other channel.
pub fn delegate_type(channel: &str) -> Option<&str> {
    channel.strip_prefix(DELEGATE_PREFIX)
}

/// v1 `configs/enums/config_type.py:ConfigTypeEnum` — the closed set of turn
/// kinds. It is closed in v1 (two members) and is a wire value, so an enum is
/// the faithful shape rather than an open trait set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConfigType {
    User,
    Scheduled,
}

impl ConfigType {
    pub const VALUES: [ConfigType; 2] = [Self::User, Self::Scheduled];

    /// v1 `.value` — the string stored in `threads`/`turn_executions.type`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Scheduled => "scheduled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::VALUES.into_iter().find(|k| k.as_str() == value)
    }
}

impl std::fmt::Display for ConfigType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// v1 `ProcessorConfig` — everything that varies between channels, immutable
/// per turn. v1 keeps the render/provider switches as `ClassVar`s on the class;
/// they are plain fields here because Rust has no class-level constants per
/// subclass, and the concrete configs set them when they build one.
#[derive(Clone, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "v1 declares these as ClassVar flags on ProcessorConfig"
)]
pub struct TurnConfig {
    pub channel: String,
    pub role: String,
    /// v1 `policy_channel` — a `PolicyChannel` enum in v1; the policy pass owns it.
    pub policy_channel: String,
    /// v1 `always_available` — the roster the turn opens with.
    pub always_available: Vec<String>,

    pub skip_transcript: bool,
    pub skip_input_row: bool,
    pub suppress_history: bool,
    pub memory_seed: bool,

    pub prompt_channel: Option<String>,
    pub external_turn_id: bool,
    pub max_steps: Option<i64>,

    pub renders_html: bool,
    pub renders_cards: bool,
    pub broadcasts_state: bool,
    pub thinking_mode: Option<String>,
    pub uses_vision_provider: bool,
    pub uses_delegate_provider: bool,

    /// v1 `type()` — `None` for a config that is not one of the turn kinds.
    pub kind: Option<ConfigType>,
}

/// v1 `Channel.for_agent(type, agent_id)` — the channel a subagent row runs
/// its own turns on.
pub fn agent_channel(kind: &str, agent_id: i64) -> String {
    format!("{DELEGATE_PREFIX}{kind}:{agent_id}")
}

/// v1 `ProcessorConfig`' class-level defaults: the base class answers for a
/// config nobody specialised, and every flag it declares is off.
impl Default for TurnConfig {
    fn default() -> Self {
        Self {
            channel: CHANNEL_USER.to_string(),
            role: "user".to_string(),
            policy_channel: String::new(),
            always_available: Vec::new(),
            skip_transcript: false,
            skip_input_row: false,
            suppress_history: false,
            memory_seed: false,
            prompt_channel: None,
            external_turn_id: false,
            max_steps: None,
            renders_html: false,
            renders_cards: false,
            broadcasts_state: false,
            thinking_mode: None,
            uses_vision_provider: false,
            uses_delegate_provider: false,
            kind: None,
        }
    }
}

impl TurnConfig {
    /// v1 `type_value()` — `type()` projected to the string the DB and the wire use.
    pub fn type_value(&self) -> Option<&str> {
        self.kind.map(ConfigType::as_str)
    }

    /// v1 `on_channel(channel)` — `copy.copy` + one field swapped. Rust has no
    /// half-copy, so this returns a new value; callers keep the old one only as
    /// long as v1 would (never: v1 rebinds `self.config`).
    pub fn on_channel(&self, channel: &str) -> Self {
        let mut clone = self.clone();
        clone.channel = channel.to_string();
        clone
    }

    /// v1 `configs.channels.config_for(config_type)` — the turn's own config for
    /// that kind. `ConfigSource` is the seam that answers it until the channels
    /// pass lands.
    pub fn system_prompt_value(&self) -> &str {
        ""
    }
}

/// v1 `configs/channels/config_for(ConfigTypeEnum)` and the `for config_type in
/// ConfigTypeEnum` walk in `_queued_config`. The concrete 14 channel configs are
/// the channels pass (decision 63 idiom 1 lands there), so the loop asks this.
pub trait ConfigSource: Send + Sync {
    /// v1 `config_for(config_type)`, whose `ValueError` for an unknown kind is
    /// `None` here — the caller's message is the same either way.
    fn config_for(&self, kind: ConfigType) -> Option<TurnConfig>;
}

/// v1 `MessageProcessor.metadata` — the loose dict the turn carries. v1 reads
/// five keys out of it (`tool_call_id`, `origin`, `response_id`, `agent`,
/// `thinking_level`, `provider_id`, `trigger_channel`, `trigger_turn_id`); the
/// accessors below are those reads, so nothing casts a `Value` by hand.
#[derive(Clone, Debug, Default)]
pub struct Metadata(pub Map<String, Value>);

use serde_json::Map;

impl Metadata {
    pub fn new(map: Map<String, Value>) -> Self {
        Self(map)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.0.insert(key.to_string(), value);
    }

    /// v1 `cast("int | None", self.metadata.get("tool_call_id"))`.
    pub fn tool_call_id(&self) -> Option<i64> {
        self.0.get("tool_call_id").and_then(Value::as_i64)
    }

    /// v1 `cast("int | None", self.metadata.get("response_id"))`.
    pub fn response_id(&self) -> Option<i64> {
        self.0.get("response_id").and_then(Value::as_i64)
    }

    /// v1 `cast("int | None", self.metadata.get("provider_id"))`.
    pub fn provider_id(&self) -> Option<i64> {
        self.0.get("provider_id").and_then(Value::as_i64)
    }

    /// v1 `thinking_level` as a `str`, only honoured when it is one.
    pub fn thinking_level(&self) -> Option<&str> {
        self.0.get("thinking_level").and_then(Value::as_str)
    }

    /// v1 `self.metadata.get("origin")` — the `{type, thread_id}` of the turn
    /// that started this one.
    pub fn origin(&self) -> Option<Map<String, Value>> {
        self.0.get("origin").and_then(Value::as_object).cloned()
    }

    /// v1 `_trigger_channel` / `_trigger_turn_id`, read once in `__init__`.
    pub fn trigger_channel(&self) -> Option<String> {
        self.0
            .get("trigger_channel")
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    pub fn trigger_turn_id(&self) -> Option<i64> {
        self.0.get("trigger_turn_id").and_then(Value::as_i64)
    }
}
