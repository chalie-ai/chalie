use super::delegate::DelegateAbility;
use super::dispatch::TurnDispatch;
pub use super::turn_error::{ContextLimit, ProviderFault, TurnFailure};
// v1: backend/services/ — the 14 services one turn drives, plus the model
// classmethods it calls through them. Wave 2 of plan/turn-loop-waves.md.
//
// v1 binds every one of these services to its message processor (`XService(mp)`)
// and reads the turn's identity off `self.mp`. There is no Rust equivalent of a
// service holding a live owner, so the direction flips: the ports below take the
// channel/turn/row they act on as arguments, and `Turn` (turn.rs) passes its own
// state in. The behaviour each port covers is the v1 method named above it — the
// logic that does not touch a subsystem a later pass owns lives in turn.rs and
// dispatch.rs, already real.
//
// Residue, stated not hidden: every port here is still unimplemented in v2
// because the subsystem behind it is a later pass — turn/tool-call/transcript
// rows are the database-services pass (laravel's db API is async, so its impl
// bridges to these sync ports), providers are the providers pass, websocket
// broadcasting its own pass, queues likewise. Nothing below is a stub: there is
// no fake impl that pretends to answer.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::models::agents::{Agent, AgentStatus};
use crate::models::compactions::Compaction;
use crate::models::plan_tasks::{PlanTask, PlanTaskStatus};
use crate::models::thread::Thread;
use crate::models::tool_calls::{ToolCall, ToolCallState};
use crate::models::transcript::Transcript;
use crate::models::turn_executions::{TurnExecution, TurnExecutionState};

use super::turn_config::{CHANNEL_USER, TurnConfig, delegate_type};

/// v1 `services/turn_execution_service.py` — the turn's lifecycle row.
///
/// `open`/`finish`/`should_stop` are the instance methods; `open_on`,
/// `open_for_role`, `lane_open` are the v1 `models/turn_execution.py` reads the
/// lane-busy test in waiters.rs calls. v1's `cancel`/`stamp_cancelled`/
/// `propagate_cancel` cascade into agents, the queue and the delegate children,
/// so they are one port each rather than a nested reimplementation here.
pub trait TurnLedger: Send + Sync {
    /// v1 `TurnExecutionService.open(broadcast=True)`.
    fn open(
        &self,
        channel: &str,
        kind: Option<&str>,
        turn_id: i64,
        input_id: Option<i64>,
    ) -> Option<TurnExecution>;

    /// v1 `should_stop()` — the one row read the loop makes between steps.
    fn cancel_requested(&self, execution_id: i64) -> bool;

    /// v1 `finish()`'s `filter(ended_at IS NULL).update(...)`; `None` when the
    /// row was already closed, which is v1's "someone else closed it".
    fn close(
        &self,
        execution_id: i64,
        state: TurnExecutionState,
        stop_reason: Option<&str>,
    ) -> Option<TurnExecution>;

    /// v1 `TurnExecution.get(id)` — the re-read `finish` falls back to.
    fn by_id(&self, execution_id: i64) -> Option<TurnExecution>;

    fn latest(&self, channel: &str, turn_id: i64) -> Option<TurnExecution>;

    /// v1 `TurnExecution.open_on(channel)`.
    fn open_on(&self, channel: &str) -> Option<TurnExecution>;

    /// v1 `TurnExecution.open_for_role(channel, role)`.
    fn open_for_role(&self, channel: &str, role: &str) -> Option<TurnExecution>;

    /// v1 `TurnExecution.lane_open(channel, type, thread_id)`.
    fn lane_open(&self, channel: &str, kind: &str, thread_id: i64) -> Option<TurnExecution>;

    /// v1 `TurnExecution.open_turn(channel, turn_id)` — the row a cancel stamps.
    fn open_turn(&self, channel: &str, turn_id: i64) -> Option<TurnExecution>;

    /// v1 `TurnExecutionService.stamp_cancelled(channel, turn_id, stop_reason)`
    /// — the row writes of a cancel, made inside one transaction. v1's
    /// `cancel_turn` wraps this and then propagates; the propagation is the
    /// loop's own (`propagate_cancel`, services/waiters.rs), because it is the
    /// coordination mesh rather than a row write.
    fn stamp_cancelled(
        &self,
        channel: &str,
        turn_id: i64,
        stop_reason: Option<&str>,
    ) -> Option<CancelledTurn>;

    /// v1 `TurnExecutionService.sweep_orphaned()` — boot, not the loop.
    fn sweep_orphaned(&self) -> Vec<TurnExecution>;

    /// v1 `AgentService.end(channel, turn_id, state, response_id)`.
    fn end_agent(
        &self,
        channel: &str,
        turn_id: i64,
        state: TurnExecutionState,
        response_id: Option<i64>,
    ) -> Option<Agent>;
}

pub const STOP_REASON_PROCESS_DEATH: &str = "process death";
pub const STOP_REASON_PARENT_STOPPED: &str = "parent stopped";

/// v1 `services/turn_execution_service.py:CancelledTurn` — what a stamp leaves
/// for the propagation: the row it closed, the agent it ended, and the calls it
/// left behind, whose child turns are cancelled next.
#[derive(Clone, Debug)]
pub struct CancelledTurn {
    pub execution: TurnExecution,
    pub agent: Option<Agent>,
    pub calls: Vec<ToolCall>,
}

/// v1 `services/transcript_service.py` — history for one channel/turn, plus the
/// row writes that make a turn's answer. `_NO_CEILING` is v1's `2_147_483_647`.
pub const NO_CEILING: i64 = 2_147_483_647;

pub trait TranscriptLog: Send + Sync {
    /// v1 `Transcript.next_turn_id(requested, channel)` — `requested` is `None`
    /// when the caller did not name a turn (v1's `turn_id == -1`).
    fn allocate_turn(&self, requested: Option<i64>, channel: &str) -> i64;

    fn turn_exists(&self, channel: &str, turn_id: i64) -> bool;

    /// v1 `TranscriptService.read()` — the fork-view branch, the settle-floor
    /// branch and the empty-assistant filter are the loop's, not this port's:
    /// this answers "the rows in this range", in id order.
    fn between(&self, channel: &str, turn_id: i64, after: i64, before: i64) -> Vec<Transcript>;

    /// v1's non-fork read: every row of the channel after the watermark.
    fn after(&self, channel: &str, after: i64) -> Vec<Transcript>;

    /// v1 `Transcript.settle0(channel, turn_id)` — the oldest settled row.
    fn settle_floor(&self, channel: &str, turn_id: i64) -> Option<i64>;

    /// v1 `Transcript.joined_since(channel, turn_id, through)`.
    fn joined_since(&self, channel: &str, turn_id: i64, through: i64) -> Vec<Transcript>;

    /// v1 `Transcript.by_turn` / `get` / `last_id` / `last_answer_id`.
    fn by_turn(&self, channel: &str, turn_id: i64) -> Vec<Transcript>;

    fn get(&self, transcript_id: i64) -> Option<Transcript>;

    fn last_id(&self, channel: &str, turn_id: i64) -> Option<i64>;

    fn last_answer_id(&self, channel: &str, turn_id: i64) -> Option<i64>;

    /// v1 `append_input` / `append_assistant` / `_append`; the returned row id
    /// is what v1 keeps in `mp.uid` / `mp.current_transcript_id`.
    fn append_input(
        &self,
        config: &TurnConfig,
        channel: &str,
        turn_id: i64,
        content: &str,
        tool_call_id: Option<i64>,
        joined: bool,
    ) -> Option<i64>;

    fn append_assistant(
        &self,
        channel: &str,
        turn_id: i64,
        content: &str,
        settled: bool,
    ) -> Option<i64>;

    /// v1 `settle(row_id)`.
    fn settle(&self, transcript_id: i64);

    /// v1 `set_deliberation_score` on the anchor row.
    fn set_deliberation_score(&self, transcript_id: i64, score: f64);

    /// v1 `models.transcript_thinking.TranscriptThinking.insert` — the thinking
    /// block of one step, filed under the row that answered.
    fn insert_thinking(&self, transcript_id: i64, trace: &str, duration_ms: i64, tokens: i64);

    /// v1 `Transcript.filter("channel", c).filter("tool_call_id", id).exists()`.
    fn has_tool_call(&self, channel: &str, tool_call_id: i64) -> bool;

    /// v1 `Transcript.delegate_turns(calls)` — the child turns those calls
    /// opened, bounded by each call's own row time (`_CHILD_ROW_LAG` is the
    /// models pass's constant, not the loop's).
    fn delegate_turns(&self, calls: &[CallWindow]) -> Vec<DelegateTurn>;
}

/// One `{call_id: (created_at, ended_at)}` entry of v1's `delegate_turns` call.
#[derive(Clone, Debug)]
pub struct CallWindow {
    pub call_id: i64,
    pub created_at: String,
    pub ended_at: Option<String>,
}

/// One row of v1's `delegate_turns` answer: `{channel, thread_id}` by call id.
#[derive(Clone, Debug)]
pub struct DelegateTurn {
    pub call_id: i64,
    pub channel: String,
    pub thread_id: i64,
}

/// v1 `services/tool_call_service.py` — the `tool_calls` rows a step writes.
/// `record`'s `emit` flag and `shown()`'s per-turn map are the loop's (dispatch.rs).
pub trait ToolCallLog: Send + Sync {
    /// v1 `start()` — `None` when there is no transcript row to hang the call on,
    /// which is v1's `debug`-and-skip.
    fn start(
        &self,
        transcript_id: Option<i64>,
        tool_name: &str,
        params: &Value,
        summary: Option<&str>,
    ) -> Option<i64>;

    /// v1 `finish(call_id, result, state, shown)` — `shown` is the text the UI
    /// gets when it differs from what the model reads (v1's `_keep_shown`).
    fn finish(
        &self,
        call_id: i64,
        result: &str,
        state: ToolCallState,
        shown: Option<&str>,
    ) -> Option<ToolCall>;

    /// v1 `record(...)` — the one-shot row for a call that never opened.
    #[expect(
        clippy::too_many_arguments,
        reason = "v1 passes these eight as keyword arguments; wrapping them in a params struct would hide which one the loop means"
    )]
    fn record(
        &self,
        transcript_id: Option<i64>,
        tool_name: &str,
        params: &Value,
        result: &str,
        state: ToolCallState,
        summary: Option<&str>,
        shown: Option<&str>,
        emit: bool,
    ) -> Option<i64>;

    /// v1 `reemit(call_id)` — re-broadcast the call after a delegate ran.
    fn reemit(&self, call_id: Option<i64>);

    /// v1 `by_exchange()` — the calls of this exchange, for the loop-steer read.
    fn by_exchange(&self, channel: &str, turn_id: i64, after: Option<i64>) -> Vec<ToolCall>;

    /// v1 `get(call_id)`.
    fn get(&self, call_id: i64) -> Option<ToolCall>;

    /// v1 `models.tool_call.ToolCall.by_turn(channel, turn_id)` — the call list
    /// `ended_on_message_parent` and `awaited` read.
    fn by_turn(&self, channel: &str, turn_id: i64) -> Vec<ToolCall>;
}

/// v1 `models.transcript.transcript.ToolCall.by_turn` through `ToolCallService`,
/// and the `cancelled` cascade's call list.
pub trait PlanBoard: Send + Sync {
    /// v1 `PlanTask.for_transcript(uid)`.
    fn for_transcript(&self, transcript_id: i64) -> Vec<PlanTask>;
}

impl PlanTaskStatus {
    /// v1 `message_processor._CLOSED_TASK = (DONE, CANCELLED)`.
    pub fn is_closed(&self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }
}

/// v1 `services/prompt_service.py` (443 lines) — the turn's system and user
/// prompts. The prompt builders are the channels pass (decision 63 idiom 1), so
/// the loop asks for the finished strings.
pub trait PromptSource: Send + Sync {
    fn system_prompt(&self, config: &TurnConfig) -> String;

    fn user_prompt(
        &self,
        config: &TurnConfig,
        channel: &str,
        turn_id: i64,
        raw_input: &str,
    ) -> String;

    /// v1 `PromptService.memory_pointers()`.
    fn memory_pointers(&self, config: &TurnConfig) -> String;

    /// v1 `PromptService.joined_line(row)` — how a message that arrived mid-turn
    /// is folded into the conversation.
    fn joined_line(&self, row: &Transcript) -> String;

    /// v1 `PromptService.image()`.
    fn image(&self, config: &TurnConfig) -> Option<Value>;
}

/// v1 `services/provider_service.py` (124) + `services/provider_cache_service.py`
/// (182) + the transient `models/provider_request.py` / `provider_response.py`.
/// Providers are their own pass; the retry ladder, the stop polling and the
/// context recovery around this call all live in turn.rs and are real.
pub trait ModelRunner: Send + Sync {
    /// v1 `ProviderService.send(request)`.
    fn send(&self, request: &ProviderRequest) -> Result<ProviderResponse, TurnFailure>;

    /// v1 `ProviderService.context_limit(provider_type)` — the window in tokens;
    /// `0` means "unknown", which is v1's falsy window and skips the check.
    fn context_limit(&self, kind: ProviderKind) -> i64;

    /// v1 `ProviderService.resolve_thinking_mode()`; an unparseable answer is
    /// `ThinkingLevel::Low` by the loop's own guard, as in v1.
    fn resolve_thinking_mode(&self, config: &TurnConfig) -> String;

    /// v1 `ProviderService.emit_retry(attempt, attempts, message)`.
    fn emit_retry(&self, attempt: i64, attempts: i64, message: &str);

    /// v1 `provider_service.aborted.is_set()` — the provider gave up on its own.
    fn is_aborted(&self) -> bool;

    /// v1 `ProviderCacheService.chat_provider(preferred)` — the provider id that
    /// answers a chat send, `None` when nothing is configured.
    fn chat_provider(&self, preferred: Option<i64>) -> Option<i64>;

    /// v1 `ProviderService.sanitize_args(value)` — the control-character scrub
    /// every param value passes through before an ability sees it.
    fn sanitize_args(&self, value: &Value) -> Value;
}

/// v1 `configs/enums/provider_type.py:ProviderType` (`VISUAL_OUTPUT` is
/// declared and unwired in v1, so it is not modelled here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Chat,
    Vision,
    Delegate,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Vision => "vision",
            Self::Delegate => "delegate",
        }
    }
}

/// v1 `configs/enums/thinking_level.py:ThinkingLevel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkingLevel {
    None,
    Low,
    Medium,
    High,
    Max,
}

impl ThinkingLevel {
    pub const VALUES: [ThinkingLevel; 5] =
        [Self::None, Self::Low, Self::Medium, Self::High, Self::Max];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Max => "max",
        }
    }

    /// v1 `ThinkingLevel(value)` raising `ValueError`, which the loop catches and
    /// answers with `LOW`.
    pub fn parse(value: &str) -> Option<Self> {
        Self::VALUES.into_iter().find(|l| l.as_str() == value)
    }
}

/// v1 `models/provider_request.py` — the transient, never-persisted send payload.
#[derive(Clone, Debug)]
pub struct ProviderRequest {
    pub system: String,
    pub messages: Vec<Value>,
    pub kind: ProviderKind,
    pub tools: Option<Vec<Value>>,
    pub thinking_mode: ThinkingLevel,
    pub format: String,
    pub cache_prefix: bool,
    pub max_tokens: Option<i64>,
    pub context_window: Option<i64>,
}

impl Default for ProviderRequest {
    fn default() -> Self {
        Self {
            system: String::new(),
            messages: Vec::new(),
            kind: ProviderKind::Chat,
            tools: None,
            thinking_mode: ThinkingLevel::Medium,
            format: "text".to_string(),
            cache_prefix: true,
            max_tokens: None,
            context_window: None,
        }
    }
}

impl ProviderRequest {
    /// v1 `resolve_max_tokens()` — an explicit ceiling, else reserve
    /// `max(10% of the window, 8000)`. v1 raises when neither is known; here the
    /// caller is told, because a silent guess is the fiction the DB column exists
    /// to eliminate.
    pub fn resolve_max_tokens(&self) -> Result<i64, String> {
        if let Some(explicit) = self.max_tokens {
            return Ok(explicit);
        }
        let Some(window) = self.context_window else {
            return Err(
                "resolve_max_tokens() needs either an explicit max_tokens or a context_window stamped by ProviderService.send()"
                    .to_string(),
            );
        };
        Ok(((window as f64 * 0.1).floor() as i64).max(8000))
    }
}

/// v1 `models/provider_response.py` — the provider-neutral response.
#[derive(Clone, Debug, Default)]
pub struct ProviderResponse {
    pub text: String,
    pub model: String,
    pub provider: Option<String>,
    pub tokens_input: Option<i64>,
    pub tokens_output: Option<i64>,
    pub tokens_thinking: Option<i64>,
    pub tokens_cache_read: Option<i64>,
    pub tokens_cache_create: Option<i64>,
    pub tool_calls: Option<Vec<Value>>,
    pub stop_reason: Option<String>,
    pub latency_ms: Option<i64>,
    pub prefill_ms: Option<f64>,
    pub decode_ms: Option<f64>,
    pub thinking_block: Option<String>,
    pub response_code: Option<i64>,
    pub native: Option<Value>,
}

impl ProviderResponse {
    /// v1 `context_tokens` — the three prompt-side counters are DISJOINT slices of
    /// one prompt, so occupancy is their sum, and `None` when the provider
    /// reported no input count at all (absent is not zero).
    pub fn context_tokens(&self) -> Option<i64> {
        let input = self.tokens_input?;
        Some(input + self.tokens_cache_read.unwrap_or(0) + self.tokens_cache_create.unwrap_or(0))
    }

    /// v1 reads `response.tool_calls` as a plain list everywhere; `None` and `[]`
    /// mean the same thing to the loop.
    pub fn calls(&self) -> Vec<ToolCallEnvelope> {
        self.tool_calls
            .as_ref()
            .map(|calls| {
                calls
                    .iter()
                    .filter_map(|call| {
                        Some(ToolCallEnvelope {
                            id: call.get("id")?.as_str()?.to_string(),
                            name: call.get("name")?.as_str()?.to_string(),
                            input: call
                                .get("input")
                                .and_then(Value::as_object)
                                .cloned()
                                .unwrap_or_default(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// One entry of v1's `response.tool_calls`: `{id, name, input}`.
#[derive(Clone, Debug)]
pub struct ToolCallEnvelope {
    pub id: String,
    pub name: String,
    pub input: Map<String, Value>,
}

/// v1 `services/compaction_service.py` (90) + `turn_compaction_service.py` (57).
pub trait CompactionLedger: Send + Sync {
    /// v1 `CompactionService.watermark()` — the id below which history is already
    /// compacted away; 0 when there is no checkpoint.
    fn watermark(&self, channel: &str) -> i64;

    /// v1 `CompactionService.get()` — the newest checkpoint row.
    fn latest(&self, channel: &str) -> Option<Compaction>;

    /// v1 `CompactionService.checkpoint(user_prompt)` — the prompt with the
    /// checkpoint spliced in.
    fn checkpoint(&self, channel: &str, user_prompt: &str) -> String;

    /// v1 `TurnCompactionService.foldable_calls(mp)` — are there this turn's own
    /// tool calls left to fold, which decides turn-vs-thread compaction.
    fn foldable_calls(&self, channel: &str, turn_id: i64) -> bool;
}

/// v1 `models.thread.Thread` (`ThreadRow`) reads and writes for one lane.
pub trait ThreadRows: Send + Sync {
    fn of(&self, channel: &str, turn_id: i64) -> Option<Thread>;

    /// v1 `set_context_size` — false when the thread row is missing, which the
    /// loop logs as "context size stored nowhere".
    fn set_context_size(&self, channel: &str, turn_id: i64, ratio: f64) -> bool;

    fn clear_context_size(&self, channel: &str, turn_id: i64, expected: f64) -> bool;

    /// v1 `set_settings(channel, turn_id, provider_id, thinking_level)`.
    fn set_settings(
        &self,
        channel: &str,
        turn_id: i64,
        provider_id: Option<i64>,
        level: &str,
    ) -> bool;

    /// v1 `threads.context_size`, the ratio a previous turn left behind. v2's
    /// `models::thread::Thread` has no such column yet (the models lane owns that
    /// file), so the loop reads it through here. Residue, stated.
    fn context_size(&self, channel: &str, turn_id: i64) -> Option<f64>;
}

/// v1 `models/message_queue.MessageQueue` + `services/message_queue_service.py`.
pub trait QueueLane: Send + Sync {
    fn oldest(&self, channel: &str, lane: i64) -> Option<QueuedMessage>;

    /// v1 `MessageQueue.waiting(channel, role, thread_id)` — the row a waiting
    /// `deliver` parks its waiter on.
    fn waiting(&self, channel: &str, role: &str, lane: i64) -> Option<QueuedMessage>;

    /// v1 `MessageQueue.lanes(channel)` — the distinct thread_ids with rows.
    fn lanes(&self, channel: &str) -> Vec<i64>;

    /// v1 `MessageQueueService.enqueue(...)`, whose bool return is "a row was
    /// written".
    #[allow(clippy::too_many_arguments, reason = "v1's enqueue keyword arguments")]
    fn enqueue(
        &self,
        channel: &str,
        role: &str,
        lane: i64,
        message: &str,
        files: &[String],
        tool_call_id: Option<i64>,
        origin: Option<&Map<String, Value>>,
        response_id: Option<i64>,
    ) -> bool;

    /// v1 the drain's `queued.delete()`.
    fn delete(&self, row_id: i64);

    /// v1 `MessageQueue.filter("channel", channel).delete()` — the dead-agent
    /// and archived-thread drops.
    fn delete_channel(&self, channel: &str);

    /// v1 `MessageQueue.filter_in("tool_call_id", ids)
    /// .filter("channel", Channel.USER.value, "!=").delete()` — the cancel
    /// cascade drops queued messages that waited on a dead call, but never the
    /// person's own.
    fn delete_queued_calls(&self, call_ids: &[i64]);
}

/// v1 `models/message_queue.MessageQueue` — the queued row as the loop sees it.
#[derive(Clone, Debug)]
pub struct QueuedMessage {
    pub id: i64,
    pub channel: String,
    pub role: String,
    pub thread_id: i64,
    pub message: String,
    pub files: Vec<String>,
    pub tool_call_id: Option<i64>,
    pub origin: Option<Map<String, Value>>,
    pub response_id: Option<i64>,
}

/// v1 `models.turn_signal.TurnSignal` + `services/websocket.py` — the turn's
/// emissions. Broadcasting is its own pass; the loop's `_atomic` hold queue,
/// which is the part that is turn logic, is in turn.rs.
pub trait Broadcaster: Send + Sync {
    fn message_queue(&self, to: &EmitTarget, turn_id: i64, lane: i64);

    fn context_size(&self, to: &EmitTarget, turn_id: i64, ratio: f64);

    fn updated(&self, to: &EmitTarget, turn_id: i64);

    fn compacting(&self, to: &EmitTarget, turn_id: i64);

    fn compacted(&self, to: &EmitTarget, turn_id: i64, saved: Option<i64>, after_id: Option<i64>);

    fn execution(&self, to: &EmitTarget, execution: &TurnExecution);

    fn agent(&self, to: &EmitTarget, agent: &Agent);
}

/// Who a turn's signal goes to. v1's `MessageProcessor.broadcast_as` answers this
/// per emission — a delegate channel gets it on its own channel only; anything
/// else only when the config broadcasts state and has a wire type — while
/// `announce` always goes to everyone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmitTarget {
    Lane { channel: String },
    Global,
}

/// v1 `MessageProcessor.broadcast_as`'s condition, and `announce`'s `Global`.
pub fn broadcast_target(channel: &str, config: &TurnConfig) -> Option<EmitTarget> {
    if delegate_type(channel).is_some() {
        return Some(EmitTarget::Lane {
            channel: channel.to_string(),
        });
    }
    if config.broadcasts_state && config.type_value().is_some() {
        return Some(EmitTarget::Global);
    }
    None
}

/// v1 `services/vault_service.get_vault_service().is_unlocked()` — a turn may not
/// open while the vault is sealed. The vault exists in v2 (`src/vault.rs`); the
/// service wrapper does not, so the loop asks for the one fact it needs.
pub trait VaultState: Send + Sync {
    fn is_unlocked(&self) -> bool;
}

/// v1 `services/agent_service.py` — the subagent rows a lane owns. It extends
/// wave 1's `AgentLookup` rather than re-declaring `archived`, so one object
/// answers both the agent tools and the loop.
pub trait AgentLane: super::agents::AgentLookup + Send + Sync {
    /// v1 `AgentService.of_channel(channel)`.
    fn of_channel(&self, channel: &str) -> Option<Agent>;

    /// v1 `Agent.insert()` on the row a delegate built in its call's metadata.
    fn spawn(&self, spawn: &NewSpawn) -> Option<Agent>;

    /// v1 `Agent.in_progress(channel, turn_id, messaged)`.
    fn in_progress(&self, channel: &str, turn_id: i64, messaged: &[i64]) -> Vec<Agent>;

    /// v1 `Agent.filter("status", WAITING).filter("spawned_by_channel", c)
    /// .filter("spawned_in_turn", t).order_by("agent_id ASC")`.
    fn waiting(&self, channel: &str, thread_id: i64) -> Vec<Agent>;

    /// v1 `Agent.resume(agent_id, turn_id)` — false when it is not RUNNING.
    fn resume(&self, agent_id: i64, turn_id: i64) -> bool;

    /// v1 `AgentService.spawn_call_id(agent)`.
    fn spawn_call_id(&self, agent: &Agent) -> Option<i64>;
}

/// v1 `Agent(type=…, prompt=…, spawned_by_channel=…, spawned_in_turn=…,
/// context_id=…, turn_id=1)` — the row a delegate spawn asks for. `id` and the
/// status default are the DB's, so they are not here.
#[derive(Clone, Debug)]
pub struct NewSpawn {
    pub r#type: String,
    pub prompt: String,
    pub spawned_by_channel: String,
    pub spawned_in_turn: i64,
    pub context_id: Option<i64>,
}

impl AgentStatus {
    /// v1 `Agent.RUNNING`.
    pub fn is_running(&self) -> bool {
        *self == Self::Running
    }

    /// v1 `agent.status in (Agent.CANCELLED, Agent.FAILED)`.
    pub fn is_stopped(&self) -> bool {
        matches!(self, Self::Cancelled | Self::Failed)
    }
}

/// v1 `services/policy_manager.py:PolicyManager.authorize` — the gate every
/// ability call runs through. Policy is its own pass; the loop's `should_stop`
/// hand-back and the permission string `"{tool}.{action}"` are real in
/// dispatch.rs.
pub trait PermissionGate: Send + Sync {
    fn authorize(
        &self,
        channel: &str,
        permission: &str,
        summary: &str,
        origin: Option<&Map<String, Value>>,
        should_stop: &dyn Fn() -> bool,
        run: &dyn Fn() -> String,
    ) -> String;
}

/// v1 `services/key_healer.py:KeyHealer.heal(params, ability.get_parameters())`
/// (146 lines, pure logic) — its own small pass; the dispatch path falls back to
/// raw params exactly as v1 does when heal raises.
pub trait KeyHealer: Send + Sync {
    fn heal(&self, params: Map<String, Value>, schema: &Map<String, Value>) -> Map<String, Value>;
}

/// v1 `services/gist_service.py` (73) + `thread_gist_message_processor.py` (73) —
/// post-turn labelling, best-effort.
pub trait GistIngest: Send + Sync {
    fn bulk_get(&self, channel: &str, turn_ids: &[i64]) -> bool;

    fn maybe_ingest(&self, channel: &str, turn_id: i64, kind: Option<&str>);
}

/// The eight services v1's `MessageProcessor.__init__` builds, plus the model
/// reads the loop calls directly. One field per v1 collaborator, so a later pass
/// fills a field without touching the loop.
#[derive(Clone, Default)]
pub struct Mesh {
    /// v1 `MessageProcessor.deliver` — the waiters half (waiters.rs, wave 2).
    pub deliverer: Option<Arc<dyn Deliverer>>,

    /// v1 `DispatchService` — waves 3+ own the pipeline; the loop only calls.
    pub dispatch: Option<Arc<dyn TurnDispatch>>,

    /// v1's delegate tools, indexed by name: the loop asks the open set for a
    /// delegate's follow-up tools and its child config, and only a delegate
    /// answers.
    pub delegates: Vec<Arc<dyn DelegateAbility>>,

    /// v1 `TurnExecutionService`.
    pub ledger: Option<Arc<dyn TurnLedger>>,
    /// v1 `TranscriptService`.
    pub transcripts: Option<Arc<dyn TranscriptLog>>,
    /// v1 `ToolCallService`.
    pub tool_calls: Option<Arc<dyn ToolCallLog>>,
    /// v1 `PromptService`.
    pub prompts: Option<Arc<dyn PromptSource>>,
    /// v1 `ProviderService` + `ProviderCacheService`.
    pub model: Option<Arc<dyn ModelRunner>>,
    /// v1 `CompactionService` + `TurnCompactionService`.
    pub compactions: Option<Arc<dyn CompactionLedger>>,
    /// v1 `models.thread.ThreadRow`.
    pub threads: Option<Arc<dyn ThreadRows>>,
    /// v1 `MessageQueue` + `MessageQueueService`.
    pub queue: Option<Arc<dyn QueueLane>>,
    /// v1 `models.turn_signal.TurnSignal` + `services.websocket.Websocket`.
    pub broadcast: Option<Arc<dyn Broadcaster>>,
    /// v1 `services.vault_service`.
    pub vault: Option<Arc<dyn VaultState>>,
    /// v1 `AgentService` (and wave 1's `AgentLookup`/`LateReplies` for the agent
    /// tools, which stay as they are).
    pub agents: Option<Arc<dyn AgentLane>>,
    /// v1 `PlanTask.for_transcript`.
    pub plans: Option<Arc<dyn PlanBoard>>,
    /// v1 `PolicyManager`.
    pub policy: Option<Arc<dyn PermissionGate>>,
    /// v1 `KeyHealer`.
    pub healer: Option<Arc<dyn KeyHealer>>,
    /// v1 `GistService`.
    pub gist: Option<Arc<dyn GistIngest>>,
    /// v1 `services/voice_transcript_service.py` (346 lines, its own pass).
    pub voice: Option<Arc<dyn VoiceSynth>>,
    /// v1 `tools/browser/session.close_session` — W3's browser lane.
    pub browser: Option<Arc<dyn BrowserLane>>,
    /// v1 `services/file_mapper_service.py` + `file_parser_service.py` +
    /// `models.transcript_file.TranscriptFile` + `services/tmp_storage.py`.
    pub attachments: Option<Arc<dyn Attachments>>,
    /// v1 `services/deliberation_score_service.py` + `deliberation_ema_service.py`.
    pub gate: Option<Arc<dyn ThinkingGate>>,
    /// v1 `services.database.Database.transaction()` — the `_atomic` window.
    pub db: Option<Arc<dyn Transactions>>,
    /// v1 `abilities._mcp_ability` — the MCP schemas `build_tools` folds in.
    pub mcp: Option<Arc<dyn crate::agent::registry::McpProxy>>,
    /// v1 `configs/channels.config_for` — the turn-kind configs a queued message
    /// is opened under (`_queued_config`, waiters.rs).
    pub configs: Option<Arc<dyn super::turn_config::ConfigSource>>,
}

/// v1 `Database.transaction()` — the commit/rollback window `_atomic` opens.
/// The guard commits on `commit()` and rolls back when dropped uncommitted.
pub trait Transactions: Send + Sync {
    fn begin(&self) -> Arc<dyn TransactionGuard>;
}

pub trait TransactionGuard: Send + Sync {
    fn commit(&self);
}

/// v1 `services/voice_transcript_service.py:VoiceTranscriptService
/// .synthesize_settled` — post-turn speech, off the turn's thread.
pub trait VoiceSynth: Send + Sync {
    fn synthesize_settled(&self, transcript_id: i64);
}

/// v1 `tools/browser/session.close_session(transcript_id)`.
pub trait BrowserLane: Send + Sync {
    fn close_session(&self, transcript_id: i64);
}

/// v1 `services/file_mapper_service.py:get_documents_path`, `services/tmp_storage.py`
/// and `services/file_parser_service.py` — the paths one turn's files live on.
pub trait Attachments: Send + Sync {
    /// v1 `FileMapperService.get_documents_path()`.
    fn documents_path(&self) -> String;

    /// v1 `services.tmp_storage.TMP_PATH_PREFIX`.
    fn tmp_prefix(&self) -> String;

    /// v1 `FileParserService().place(real, name=…, subdir="uploads")`.
    fn place(&self, real: &str, name: &str, subdir: &str) -> Option<String>;

    /// v1 `FileParserService().index(path)`.
    fn index(&self, path: &str);

    /// v1 `TranscriptFile(transcript_id=…, path=…).link()`.
    fn link(&self, transcript_id: i64, rel_path: &str);
}

/// v1 `DeliberationScoreService().classify` then
/// `DeliberationEmaService().update_and_bucket` — the two calls the thinking gate
/// makes; the gate's default-to-low and its score write stay in turn.rs.
pub trait ThinkingGate: Send + Sync {
    fn classify(&self, input: &str) -> Option<f64>;

    /// v1 `update_and_bucket(score)`'s bucket, one of `low|medium|high`.
    fn bucket(&self, score: f64) -> String;
}

/// A turn cannot run without these four; everything else degrades the way v1
/// degrades when a service write fails.
pub const REQUIRED_PORTS: [&str; 4] = [
    "TurnLedger (turn_execution_service)",
    "TranscriptLog (transcript_service)",
    "ToolCallLog (tool_call_service)",
    "ModelRunner (provider_service)",
];

/// v1 `models.plan_task.PLAN_NUDGE` — the line appended when a plan is left open.
pub const PLAN_NUDGE: &str = "[plan] Your plan tasks are not all closed. Update or advance them, or cancel what you will not do, then answer.";

/// v1 `abilities/plan.py:PlanAbility.NAME`.
pub const PLAN_TOOL: &str = "plan";
/// v1 `abilities/message_parent.py:MessageParentAbility.NAME`.
pub const MESSAGE_PARENT_TOOL: &str = "message_parent";
/// v1 `abilities/turn_compaction.py:TurnCompaction.NAME`.
pub const TURN_COMPACTION_TOOL: &str = "turn_compaction";
/// v1 `abilities/thread_compaction.py:ThreadCompaction.NAME`.
pub const THREAD_COMPACTION_TOOL: &str = "thread_compaction";
/// v1 `abilities/message_subagent.py:MessageSubagentAbility.NAME`.
pub const MESSAGE_SUBAGENT_TOOL: &str = "message_subagent";
/// v1 `abilities/message_thread.py:MessageThreadAbility.NAME`.
pub const MESSAGE_THREAD_TOOL: &str = "message_thread";

/// v1 `abilities/plan.py:plans(config)` — does this turn run with the plan tool.
pub fn plans(config: &TurnConfig) -> bool {
    config.always_available.iter().any(|name| name == PLAN_TOOL)
}

/// v1 `abilities/message_parent.py:holds(agent)` — a subagent the person's own
/// channel spawned may always write back to its caller.
pub fn holds(agent: Option<&Agent>) -> bool {
    agent.is_some_and(|agent| agent.spawned_by_channel == CHANNEL_USER)
}

/// v1 `services/turn_compaction_service.py:COMPACTIONS` — the calls a model
/// never made, so they never end a turn.
pub const COMPACTIONS: [&str; 2] = [THREAD_COMPACTION_TOOL, TURN_COMPACTION_TOOL];

/// v1 `abilities/message_subagent.py:awaits_reply(channel, turn_id)` — an answer
/// is still owed: a subagent this turn spawned, or one it sent a
/// `message_subagent` to, is running or waiting for its caller's reply.
pub fn awaits_reply(
    agents: &dyn AgentLane,
    calls: &dyn ToolCallLog,
    channel: &str,
    turn_id: i64,
) -> bool {
    let messaged: Vec<i64> = calls
        .by_turn(channel, turn_id)
        .iter()
        .filter(|call| call.tool_name == MESSAGE_SUBAGENT_TOOL && call.state == ToolCallState::Done)
        .filter_map(|call| {
            call.params
                .as_ref()
                .and_then(|params| params.get("agent_id"))
                .and_then(Value::as_i64)
        })
        .collect();
    agents
        .in_progress(channel, turn_id, &messaged)
        .iter()
        .any(|agent| !agents.archived(agent))
}

/// v1 `abilities/message_parent.py:_last_model_call` — the turn's last call the
/// model actually made, compaction calls excluded.
pub fn last_model_call(calls: &dyn ToolCallLog, channel: &str, turn_id: i64) -> Option<ToolCall> {
    calls
        .by_turn(channel, turn_id)
        .into_iter()
        .rfind(|call| !COMPACTIONS.contains(&call.tool_name.as_str()))
}

/// v1 `abilities/message_parent.py:ended_on_message_parent(channel, turn_id)` —
/// the turn's last real call was a finished `message_parent`, so it wrote home.
pub fn ended_on_message_parent(calls: &dyn ToolCallLog, channel: &str, turn_id: i64) -> bool {
    last_model_call(calls, channel, turn_id).is_some_and(|call| {
        call.tool_name == MESSAGE_PARENT_TOOL && call.state == ToolCallState::Done
    })
}

impl Mesh {
    /// The four ports a turn cannot run without. v1 builds its services in
    /// `__init__` and crashes without them; Rust names the missing one.
    pub fn require_core(&self) -> Result<(), TurnFailure> {
        self.require_ledger()?;
        self.require_transcripts()?;
        self.require_tool_calls()?;
        self.require_model()?;
        Ok(())
    }

    pub fn require_ledger(&self) -> Result<&Arc<dyn TurnLedger>, TurnFailure> {
        self.ledger
            .as_ref()
            .ok_or_else(|| TurnFailure::other("TurnLedger (turn_execution_service) is not wired"))
    }

    pub fn require_transcripts(&self) -> Result<&Arc<dyn TranscriptLog>, TurnFailure> {
        self.transcripts
            .as_ref()
            .ok_or_else(|| TurnFailure::other("TranscriptLog (transcript_service) is not wired"))
    }

    pub fn require_tool_calls(&self) -> Result<&Arc<dyn ToolCallLog>, TurnFailure> {
        self.tool_calls
            .as_ref()
            .ok_or_else(|| TurnFailure::other("ToolCallLog (tool_call_service) is not wired"))
    }

    pub fn require_prompts(&self) -> Result<&Arc<dyn PromptSource>, TurnFailure> {
        self.prompts
            .as_ref()
            .ok_or_else(|| TurnFailure::other("PromptSource (prompt_service) is not wired"))
    }

    pub fn require_model(&self) -> Result<&Arc<dyn ModelRunner>, TurnFailure> {
        self.model
            .as_ref()
            .ok_or_else(|| TurnFailure::other("ModelRunner (provider_service) is not wired"))
    }

    pub fn require_compactions(&self) -> Result<&Arc<dyn CompactionLedger>, TurnFailure> {
        self.compactions
            .as_ref()
            .ok_or_else(|| TurnFailure::other("CompactionLedger is not wired"))
    }

    pub fn require_threads(&self) -> Result<&Arc<dyn ThreadRows>, TurnFailure> {
        self.threads
            .as_ref()
            .ok_or_else(|| TurnFailure::other("ThreadRows is not wired"))
    }

    pub fn require_queue(&self) -> Result<&Arc<dyn QueueLane>, TurnFailure> {
        self.queue
            .as_ref()
            .ok_or_else(|| TurnFailure::other("QueueLane is not wired"))
    }

    pub fn require_agents(&self) -> Result<&Arc<dyn AgentLane>, TurnFailure> {
        self.agents
            .as_ref()
            .ok_or_else(|| TurnFailure::other("AgentLane (agent_service) is not wired"))
    }

    pub fn require_plans(&self) -> Result<&Arc<dyn PlanBoard>, TurnFailure> {
        self.plans
            .as_ref()
            .ok_or_else(|| TurnFailure::other("PlanBoard (plan_task) is not wired"))
    }

    pub fn require_vault(&self) -> Result<&Arc<dyn VaultState>, TurnFailure> {
        self.vault
            .as_ref()
            .ok_or_else(|| TurnFailure::other("VaultState (vault_service) is not wired"))
    }

    /// Optional ports: v1 logs and carries on when these writes fail, so the
    /// loop asks for them rather than requiring them.
    pub fn emitter(&self) -> Option<&Arc<dyn Broadcaster>> {
        self.broadcast.as_ref()
    }

    pub fn policy(&self) -> Option<&Arc<dyn PermissionGate>> {
        self.policy.as_ref()
    }

    pub fn key_healer(&self) -> Option<&Arc<dyn KeyHealer>> {
        self.healer.as_ref()
    }

    pub fn gists(&self) -> Option<&Arc<dyn GistIngest>> {
        self.gist.as_ref()
    }

    pub fn speech(&self) -> Option<&Arc<dyn VoiceSynth>> {
        self.voice.as_ref()
    }

    pub fn browser_tab(&self) -> Option<&Arc<dyn BrowserLane>> {
        self.browser.as_ref()
    }

    pub fn files(&self) -> Option<&Arc<dyn Attachments>> {
        self.attachments.as_ref()
    }

    pub fn thinking_gate(&self) -> Option<&Arc<dyn ThinkingGate>> {
        self.gate.as_ref()
    }

    /// v1 `configs/channels.config_for(config_type)`.
    pub fn require_configs(
        &self,
    ) -> Result<&Arc<dyn super::turn_config::ConfigSource>, TurnFailure> {
        self.configs
            .as_ref()
            .ok_or_else(|| TurnFailure::other("ConfigSource (configs/channels) is not wired"))
    }

    /// v1 `Database.transaction()` — the window `_atomic` opens. The emissions
    /// made inside it are held by the turn until the window commits.
    pub fn window(&self) -> Option<Arc<dyn TransactionGuard>> {
        self.db.as_ref().map(|db| db.begin())
    }

    // The same ports as owned handles. A turn holds `Arc<Mesh>` and mutates its
    // own state in the same call, so it needs a handle it owns rather than a
    // borrow of the mesh; these are those, one line each.
    pub fn ledger_rc(&self) -> Result<Arc<dyn TurnLedger>, TurnFailure> {
        self.require_ledger().map(|port| (*port).clone())
    }

    pub fn transcripts_rc(&self) -> Result<Arc<dyn TranscriptLog>, TurnFailure> {
        self.require_transcripts().map(|port| (*port).clone())
    }

    pub fn tool_calls_rc(&self) -> Result<Arc<dyn ToolCallLog>, TurnFailure> {
        self.require_tool_calls().map(|port| (*port).clone())
    }

    pub fn prompts_rc(&self) -> Result<Arc<dyn PromptSource>, TurnFailure> {
        self.require_prompts().map(|port| (*port).clone())
    }

    pub fn model_rc(&self) -> Result<Arc<dyn ModelRunner>, TurnFailure> {
        self.require_model().map(|port| (*port).clone())
    }

    pub fn compactions_rc(&self) -> Result<Arc<dyn CompactionLedger>, TurnFailure> {
        self.require_compactions().map(|port| (*port).clone())
    }

    pub fn threads_rc(&self) -> Result<Arc<dyn ThreadRows>, TurnFailure> {
        self.require_threads().map(|port| (*port).clone())
    }

    pub fn queue_rc(&self) -> Result<Arc<dyn QueueLane>, TurnFailure> {
        self.require_queue().map(|port| (*port).clone())
    }

    pub fn agents_rc(&self) -> Result<Arc<dyn AgentLane>, TurnFailure> {
        self.require_agents().map(|port| (*port).clone())
    }

    pub fn plans_rc(&self) -> Result<Arc<dyn PlanBoard>, TurnFailure> {
        self.require_plans().map(|port| (*port).clone())
    }
}

/// v1 `ContextLimit` raised by the growth and threshold checks.
pub fn context_limit(occupied: i64, window: i64, reason: &str) -> ContextLimit {
    ContextLimit {
        message: reason.to_string(),
        window,
        measured: occupied,
        provider: String::new(),
        model: String::new(),
    }
}

/// v1 `MessageProcessor.deliver`/`_drain_lane`: the waiters half's entry point.
/// Wave 2 declares the port here because `reply_to_caller` (delegate.rs) is the
/// first caller; the table itself — who is waiting, which lane a reply wakes —
/// is waiters.rs, recorded as wave 2's residue.
pub trait Deliverer: Send + Sync {
    /// v1 `MessageProcessor.deliver(config, text, role=…, thread_id=…,
    /// tool_call_id=…, response_id=…)`. The turn id the message opened, or
    /// `None` when it was queued behind a turn already running.
    fn deliver(&self, delivery: &super::turn::Delivery) -> Result<Option<i64>, TurnFailure>;
}

/// v1's `wait=True` overload of the same `deliver`: the caller parks on the
/// queued row and blocks until that message's turn has opened and finished. A
/// child of `Deliverer` rather than a `wait` flag on its argument, so a caller
/// that only fires and forgets never sees the blocking half (decision 63: a
/// child adds to its parent, it does not widen the parent's signature).
pub trait BlockingDeliverer: Deliverer {
    /// v1 `deliver(..., wait=True)` → `waiter.future.result()` → `mp.result()`.
    fn deliver_and_wait(&self, delivery: &super::turn::Delivery) -> Result<String, TurnFailure>;
}

impl Mesh {
    /// The delegate registered under `name`, if any answer under that name.
    pub fn delegate(&self, name: &str) -> Option<&dyn DelegateAbility> {
        self.delegates
            .iter()
            .find(|delegate| delegate.name() == name)
            .map(|delegate| delegate.as_ref())
    }

    /// The waiters table, when the process runs one.
    pub fn require_deliverer(&self) -> Result<&Arc<dyn Deliverer>, TurnFailure> {
        self.deliverer.as_ref().ok_or_else(|| {
            TurnFailure::other("MessageProcessor.deliver (the waiters table) is not wired")
        })
    }
}

impl Mesh {
    /// v1 `DispatchService`, when the tool pass has wired one.
    pub fn require_dispatch(&self) -> Result<&Arc<dyn TurnDispatch>, TurnFailure> {
        self.dispatch.as_ref().ok_or_else(|| {
            TurnFailure::other("DispatchService (the tool dispatch pass) is not wired")
        })
    }
}
