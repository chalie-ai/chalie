// v1: `backend/abilities/_delegate.py` (267 lines at tip 3e356f5d) — the
// `DelegateAbility` base class (decision 63's ABC, deferred out of wave 1) and
// the module's seven free functions. Wave 2 of plan/turn-loop-waves.md.
//
// `child_config` is the one abstractmethod v1 declares, and it keeps that role
// here. It is named differently from anything `Ability` declares, which is the
// E0034 trap fork row 5 warns about: a sub-trait that re-declares a parent's
// method name makes every call ambiguous.
//
// The child-turn half of v1 (`DelegateAbility.spawn`, and `reply_to_caller`'s
// `MessageProcessor.deliver`) goes through the `Mesh` ports — `AgentLane` for
// the child's row, `ToolCallLog` for the spawn call, `Deliverer` for the reply.
// `Deliverer` is wave 2's own waiters half (waiters.rs), so it is declared in
// mesh.rs with the surrounding logic here real.

use serde_json::{Map, Value};

use crate::models::agents::Agent;
use crate::models::tool_calls::ToolCall;
use crate::models::transcript::Transcript;

use super::ability::Ability;
use super::mesh::{
    AgentLane, MESSAGE_PARENT_TOOL, MESSAGE_SUBAGENT_TOOL, MESSAGE_THREAD_TOOL, Mesh,
    STOP_REASON_PARENT_STOPPED, ToolCallLog, TranscriptLog,
};
use super::result::{READ_CAP_CHARS, ToolResult};
use super::turn::Delivery;
use super::turn_config::{ConfigType, TurnConfig, agent_channel};
use super::turn_error::TurnFailure;

/// v1 `_delegate.USER_STOPPED_TEXT`.
pub const USER_STOPPED_TEXT: &str = "The user stopped this subagent before it finished. Do not retry it or delegate the same task again; answer with what you already have, or tell the user it was stopped.";

/// v1 `_delegate.CRASHED_TEXT`.
pub const CRASHED_TEXT: &str = "The subagent crashed before producing an answer.";

/// v1 `_delegate.replies_late` — only the user's own turns answer late.
pub fn replies_late(kind: Option<ConfigType>) -> bool {
    kind == Some(ConfigType::User)
}

/// v1 `_delegate.reply_label`.
pub fn reply_label(name: &str, n: i64) -> String {
    format!("Reply from {name} #{n}")
}

/// v1 `_delegate.DelegateAbility`: the base of the tools that run a child turn.
/// A child of `Ability`, so an ability that delegates calls the parent's
/// contract and appends the child-turn half — `follow_up` is that append, the
/// parent's own follow-up text coming first.
pub trait DelegateAbility: Ability {
    /// v1's only `@abstractmethod`: the config the delegate runs for the chat,
    /// `None` when it runs no turn.
    fn child_config(&self, caller: &TurnConfig) -> Option<TurnConfig>;

    /// v1 `DelegateAbility.FOLLOW_UP_TOOLS` — the names a child may answer to.
    fn follow_up_tools(&self) -> Vec<String> {
        Vec::new()
    }

    /// v1 `DelegateAbility.answer_follow_on`: the follow-on call a delegate asks
    /// the loop to make after its answer. No delegate asks by default.
    fn answer_follow_on(&self, _params: &Value) -> Option<(String, Value)> {
        None
    }

    /// v1 `DelegateAbility.started`: the child is running and its answer comes
    /// back as a reply, so the tool result says so.
    fn started(&self, agent_id: i64) -> ToolResult {
        ToolResult::ok(
            Value::String(format!(
                "Subagent #{agent_id} started. It will report back to you when it finishes."
            )),
            None,
            Map::new(),
        )
    }
}

/// v1 `_delegate.delegate_result`.
pub fn delegate_result(result: &str, hint: &str) -> ToolResult {
    if result.trim().is_empty() {
        return ToolResult::err(
            "The delegate finished without producing an answer (it exhausted its iteration budget or was cancelled).",
            "delegate-no-answer",
            Some(hint.to_string()),
            Vec::new(),
            Map::new(),
        );
    }
    ToolResult::ok(Value::String(result.to_string()), None, Map::new())
}

/// v1 `_delegate.replying_tools` — the tools a late reply may arrive through.
pub fn replying_tools(delegate: Option<&dyn DelegateAbility>, tool_name: &str) -> Vec<String> {
    if tool_name == MESSAGE_PARENT_TOOL {
        return vec![MESSAGE_SUBAGENT_TOOL.to_string()];
    }
    if tool_name == MESSAGE_THREAD_TOOL {
        return vec![MESSAGE_THREAD_TOOL.to_string()];
    }
    let Some(delegate) = delegate else {
        return Vec::new();
    };
    let mut names = vec![delegate.name()];
    names.extend(delegate.follow_up_tools());
    names
}

/// v1 `_delegate.agent_config`: the config a stored subagent row runs under.
/// v1 reads `agent.channel`, which `models/agent.py:60` derives as
/// `Channel.for_agent(type, agent_id)`; the `agents` row has no channel column,
/// so Rust calls the same derivation.
pub fn agent_config(
    delegate: &dyn DelegateAbility,
    agent: &Agent,
    user: &TurnConfig,
) -> Result<TurnConfig, TurnFailure> {
    let Some(config) = delegate.child_config(user) else {
        return Err(TurnFailure::other(format!(
            "subagent #{}: {} runs no turn for the chat",
            agent.agent_id, agent.r#type
        )));
    };
    Ok(config.on_channel(&agent_channel(&agent.r#type, agent.agent_id)))
}

/// v1 `_delegate.call_params` — the params the spawn call carried.
pub fn call_params(call: &ToolCall) -> Value {
    call.params
        .clone()
        .map_or_else(|| Value::Object(Map::new()), |params| params.0)
}

/// v1 `_delegate.delegate_call`: the spawn call a transcript row belongs to.
pub fn delegate_call(calls: &dyn ToolCallLog, row: &Transcript, agent: &Agent) -> Option<ToolCall> {
    let link = row.tool_call_id.as_deref()?;
    let id: i64 = link.parse().ok()?;
    let call = calls.get(id)?;
    (call.tool_name == agent.r#type).then_some(call)
}

/// v1 `_delegate.reply_to_caller`: the end-of-turn hook that carries a
/// subagent's answer back to the channel that delegated it. The two branches
/// v1 takes — no reply when the subagent ended on a message to its caller or
/// was stopped by it, and a reply of one of four texts otherwise — are both
/// here; the delivery itself is the waiters half's `Deliverer`.
pub fn reply_to_caller(
    mesh: &Mesh,
    agents: &dyn AgentLane,
    calls: &dyn ToolCallLog,
    transcripts: &dyn TranscriptLog,
    channel: &str,
    turn_id: i64,
    answer: &str,
) -> Result<(), TurnFailure> {
    let Some(agent) = agents.of_channel(channel) else {
        return Ok(());
    };
    if !super::mesh::holds(Some(&agent)) {
        return Ok(());
    }
    let rows = transcripts.by_turn(channel, turn_id);
    if rows.first().is_some_and(|row| row.role == *"memory") {
        return Ok(());
    }
    let name = agent.r#type.clone();
    let Some(execution) = mesh.require_ledger()?.latest(channel, turn_id) else {
        return Err(TurnFailure::other(format!(
            "{name} #{} turn {turn_id} ended without a closed turn execution",
            agent.agent_id
        )));
    };
    let mut response_id = None;
    let text = match execution.state {
        crate::models::turn_executions::TurnExecutionState::Completed => {
            if super::mesh::ended_on_message_parent(calls, channel, turn_id) {
                return Ok(());
            }
            if answer.trim().is_empty() {
                format!("This {name} finished without an answer.")
            } else {
                response_id = transcripts.last_answer_id(channel, turn_id);
                if response_id.is_none() {
                    return Err(TurnFailure::other(format!(
                        "{name} #{} turn {turn_id} answered without a settled row",
                        agent.agent_id
                    )));
                }
                if answer.chars().count() > READ_CAP_CHARS {
                    // v1 hands the overflow to the download path; the file
                    // half is a later pass, so the text goes as it is.
                    answer.to_string()
                } else {
                    answer.to_string()
                }
            }
        }
        crate::models::turn_executions::TurnExecutionState::Cancelled => {
            if execution.stop_reason.as_deref() == Some(STOP_REASON_PARENT_STOPPED) {
                return Ok(());
            }
            USER_STOPPED_TEXT.to_string()
        }
        crate::models::turn_executions::TurnExecutionState::Crashed => CRASHED_TEXT.to_string(),
        state => {
            return Err(TurnFailure::other(format!(
                "{name} #{} turn {turn_id} ended in unexpected state {state:?}",
                agent.agent_id
            )));
        }
    };
    let Some(call_id) = agents.spawn_call_id(&agent) else {
        return Err(TurnFailure::other(format!(
            "{name} #{}: the call that spawned it no longer exists",
            agent.agent_id
        )));
    };
    mesh.require_deliverer()?.deliver(&Delivery {
        role: agent_channel(&agent.r#type, agent.agent_id),
        thread_id: agent.spawned_in_turn,
        tool_call_id: Some(call_id),
        response_id,
        content: text,
        ..Delivery::default()
    })?;
    Ok(())
}
