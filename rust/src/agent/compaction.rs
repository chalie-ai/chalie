// v1: backend/abilities/_compaction_config.py
//
// `services/processor_config.py` (the frozen dataclass this subclasses) is a later
// wave, so the config carries the exact values v1's `__init__` passes to it rather
// than a half-ported base. `Channel.COMPACTION.value` and `PolicyChannel.SUBCONSCIOUS`
// are wire strings; the v2 enums that hold them are not in this lane, so the
// literals are spelled out here.

use super::prompt::Prompted;

/// v1 `COMPACTION_FLOOR_CHARS` — a summary shorter than this is not worth a turn.
pub const COMPACTION_FLOOR_CHARS: usize = 300;

/// v1 `Channel.COMPACTION.value`.
pub const CHANNEL: &str = "compaction";

/// v1 `role="compaction"`.
pub const ROLE: &str = "compaction";

/// v1 `PolicyChannel.SUBCONSCIOUS`.
pub const POLICY_CHANNEL: &str = "subconscious";

/// v1 `CompactionConfig.thinking_mode` — the only channel config that pins it to
/// `"high"`; every other one inherits `None`.
pub const THINKING_MODE: &str = "high";

/// v1 `CompactionConfig` — what varies for a turn that is folding its own steps into
/// a summary. Immutable per turn, like v1's frozen dataclass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionConfig {
    pub channel: String,
    pub role: String,
    pub policy_channel: String,
    /// v1 `always_available=[]` — the compaction turn is handed no tools.
    pub always_available: Vec<String>,
    pub skip_transcript: bool,
    pub skip_input_row: bool,
    pub suppress_history: bool,
    pub memory_seed: bool,
    /// v1 `ProcessorConfig.max_steps` / `prompt_channel` / `external_turn_id` stay at
    /// their dataclass defaults for this config.
    pub max_steps: Option<u32>,
    pub prompt_channel: Option<String>,
    pub external_turn_id: bool,
}

impl Default for CompactionConfig {
    /// v1 `CompactionConfig.__init__`.
    fn default() -> Self {
        Self {
            channel: CHANNEL.to_string(),
            role: ROLE.to_string(),
            policy_channel: POLICY_CHANNEL.to_string(),
            always_available: Vec::new(),
            skip_transcript: true,
            skip_input_row: true,
            suppress_history: true,
            memory_seed: false,
            max_steps: None,
            prompt_channel: None,
            external_turn_id: false,
        }
    }
}

impl Prompted for CompactionConfig {
    /// v1 `CompactionConfig` writes no prompt of its own: it inherits
    /// `ProcessorConfig.system_prompt`, which is `""`. The compaction instruction is
    /// built by the compaction service, not by the config.
    fn base_prompt(&self) -> String {
        String::new()
    }
}

impl CompactionConfig {
    /// v1 `thinking_mode`, as an accessor, so a later wave reading the config does
    /// not have to know which const carries it.
    pub fn thinking_mode(&self) -> String {
        THINKING_MODE.to_string()
    }
}
