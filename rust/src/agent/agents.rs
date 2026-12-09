// v1: backend/abilities/_agents.py
// `Result<_, ToolResult>` is v1's `X | ToolResult` union: the error arm IS the
// payload the model reads, and `?` is what makes a bag or a tool read like the
// Python. `ToolResult` is 296 bytes, so clippy wants it boxed; boxing it would put
// an unwrap in every ability's error path for a copy on a cold path. `expect` not
// `allow`: if `ToolResult` ever shrinks, the gate tells us to delete this line.
#![expect(clippy::result_large_err, reason = "v1 returns the envelope by value")]

use serde_json::Map;

use crate::models::agents::Agent;

use super::ability::Ability;
use super::result::ToolResult;
use super::vocabulary::AbilityCategory;

/// What a management tool answers for an archived subagent, read by the model.
pub const ARCHIVED_TEXT: &str =
    "Subagent {type} #{agent_id} has been archived. Spawn a new one for this work.";

/// v1 `AgentAbility.CATEGORY`.
pub const CATEGORY: AbilityCategory = AbilityCategory::Delegate;

/// v1 `AgentAbility.get_search_tooltip` — concrete agent tools call this.
pub fn search_tooltip<A: Ability + ?Sized>(ability: &A) -> String {
    ability.get_summary()
}

/// The two `MessageProcessor` facts an agent tool reads.
pub struct Bound {
    pub channel: String,
    pub config_type: String,
}

/// v1 `RuntimeError` from `bound()` when the tool was dispatched without one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundError(pub String);

impl std::fmt::Display for BoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BoundError {}

/// v1 `abilities._delegate.replies_late(config.type())` — the delegate layer is a
/// later wave, so the caller answers it.
pub trait LateReplies: Send + Sync {
    fn replies_late(&self, config_type: &str) -> bool;
}

/// v1 `models.agent.Agent.by_id` and `services.agent_service.AgentService.archived`
/// (running is never archived; otherwise the response transcript must be younger
/// than `ARCHIVE_AFTER`, seven days). Both are DB reads on the services wave, so the
/// caller supplies them.
pub trait AgentLookup: Send + Sync {
    fn by_id(&self, agent_id: i64) -> Option<Agent>;

    fn archived(&self, agent: &Agent) -> bool;
}

pub trait AgentAbility: Ability {
    /// v1 `bound()`.
    fn bound<'a>(&self, bound: Option<&'a Bound>) -> Result<&'a Bound, BoundError> {
        bound.ok_or_else(|| {
            BoundError(format!(
                "{}.run() dispatched without a bound MessageProcessor",
                self.name()
            ))
        })
    }

    /// v1 `mine` — only the person's chat manages subagents, and only the ones it spawned.
    fn mine(&self, bound: &Bound, late: &dyn LateReplies, agent: &Agent) -> bool {
        late.replies_late(&bound.config_type) && agent.spawned_by_channel == bound.channel
    }

    /// v1 `owned` — `not_found` for one it may not manage, `agent-archived` for one
    /// of its own that is archived.
    fn owned(
        &self,
        lookup: &dyn AgentLookup,
        bound: &Bound,
        late: &dyn LateReplies,
        agent_id: i64,
    ) -> Result<Agent, ToolResult> {
        let Some(agent) = lookup.by_id(agent_id) else {
            return Err(not_found(agent_id));
        };
        if !self.mine(bound, late, &agent) {
            return Err(not_found(agent_id));
        }
        if lookup.archived(&agent) {
            return Err(ToolResult::err(
                &archived_text(&agent),
                "agent-archived",
                None,
                Vec::new(),
                Map::new(),
            ));
        }
        Ok(agent)
    }
}

/// v1 `not_found` — the one answer for a subagent the caller may not manage.
pub fn not_found(agent_id: i64) -> ToolResult {
    ToolResult::err(
        &format!("No subagent with agent_id {agent_id}."),
        "agent-not-found",
        None,
        Vec::new(),
        Map::new(),
    )
}

/// v1 `label` — how a subagent is named to the model.
pub fn label(agent: &Agent) -> String {
    format!("{} #{}", agent.r#type, agent.agent_id)
}

pub fn archived_text(agent: &Agent) -> String {
    ARCHIVED_TEXT
        .replace("{type}", &agent.r#type)
        .replace("{agent_id}", &agent.agent_id.to_string())
}
