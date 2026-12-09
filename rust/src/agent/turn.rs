// v1: backend/controllers/message_processor.py (1,164 lines at tip 3e356f5d) —
// the turn's step loop, its waiters-free half. Wave 2 of plan/turn-loop-waves.md.
//
// The file splits at the seam v1 already has: this module is the turn's own
// state and the `_drive`/`_step`/`_settle` recursion (a `loop` here, since Rust
// would blow the stack the way v1's recursion risks); `turn_send.rs` is the
// send side (`_send_fitting`, the retry ladder, the context accounting, the
// conversation store); `waiters.rs` is the lane half (`deliver`, `drain`, the
// waiters table, cancellation); `dispatch.rs` is `DispatchService`; and
// `delegate.rs` is `abilities/_delegate.py`.
//
// v1's class holds 14 services built in `__init__`. Rust holds one `Mesh`
// (mesh.rs) of ports, so every v1 `self.<service>.<method>` below reads as
// `self.mesh.require_<port>()?` and then the same call with the turn's own
// channel/turn/row ids passed in — the direction flip mesh.rs documents.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::models::agents::Agent;
use crate::models::transcript::Transcript;
use crate::models::turn_executions::{TurnExecution, TurnExecutionState};

use super::mesh::{
    EmitTarget, PLAN_NUDGE, PLAN_TOOL, ProviderResponse, ToolCallEnvelope, broadcast_target,
};
use super::registry::Registry;
use super::result::{Status, ToolResult};
use super::turn_config::{CHANNEL_USER, Metadata, TurnConfig};
use super::turn_error::TurnFailure;

/// v1 `_PROVIDER_RETRY_WAITS_S`.
pub const PROVIDER_RETRY_WAITS_S: [f64; 10] =
    [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0];

/// v1 `_RETRY_STOP_POLL_S`.
pub const RETRY_STOP_POLL_S: f64 = 1.0;

/// v1 `_RUNAWAY_TEXT_LIMIT`.
pub const RUNAWAY_TEXT_LIMIT: usize = 3;

/// v1 `_EMPTY_COMPLETION_STEER_LIMIT`.
pub const EMPTY_COMPLETION_STEER_LIMIT: i64 = 2;

/// v1 `_CONTEXT_LIMIT_RECOVERY_LIMIT`.
pub const CONTEXT_LIMIT_RECOVERY_LIMIT: i64 = 3;

/// v1 `_STEP_COMPACTION_AT`.
pub const STEP_COMPACTION_AT: f64 = 0.9;

/// v1 `_GROWTH_MARGIN_STEPS`.
pub const GROWTH_MARGIN_STEPS: i64 = 2;

/// v1 `_PREEMPTIVE_COMPACTION_AT`.
pub const PREEMPTIVE_COMPACTION_AT: f64 = 0.85;

/// v1 `_EMPTY_COMPLETION_STEER`.
pub const EMPTY_COMPLETION_STEER: &str = "Your previous reply was empty — no message and no tool calls. An empty reply is never a valid answer. Address the user's request now: call the tools you need, or write your reply.";

/// The turn's mutable state — v1 `MessageProcessor`'s attributes. Not a god
/// struct: it carries no behaviour beyond its own invariants, and every
/// collaborator is a port on the `Mesh` the turn holds.
#[derive(Clone, Debug)]
pub struct TurnState {
    pub config: TurnConfig,
    /// v1 `_text_emissions`' companion: the text shown per call id.
    pub shown: HashMap<i64, String>,
    /// v1 `_context_size` read off the thread row at setup.
    pub previous_context_size: f64,
    pub raw_input: String,
    pub metadata: Metadata,
    pub channel: String,
    pub turn_id: i64,
    /// v1 `self._forked` — `turn_id != -1`, or what `external_turn_id` found.
    pub forked: bool,

    pub uid: Option<i64>,
    pub current_transcript_id: Option<i64>,
    pub execution: Option<TurnExecution>,
    pub agent: Option<Agent>,
    pub previous_turn_id: Option<i64>,
    pub active_tools: Vec<String>,
    pub thinking_level: String,
    pub thinking_override: Option<String>,
    pub provider_id: Option<i64>,
    pub turn_compacted_call_id: Option<i64>,
    pub seeding_turn_zero: bool,
    pub placed_attachments: Vec<String>,
    pub trigger_channel: Option<String>,
    pub trigger_turn_id: Option<i64>,

    /// v1 `_text_emissions`, the runaway-loop counter.
    pub text_emissions: HashMap<String, usize>,
    /// v1 `_model_steps`, the step count `max_steps` caps.
    pub model_steps: i64,
    pub empty_completions: i64,
    pub system: String,
    pub conversation: Vec<Value>,
    pub idle_since_nudge: bool,
    pub context_limit_hits: i64,
    pub context_occupied: Option<i64>,
    pub last_response: Option<ProviderResponse>,
    pub compaction_tokens_saved: Option<i64>,
    pub consumed_through: i64,
    pub consumed_joins: HashMap<i64, Vec<Transcript>>,
    pub waiting_reminder: String,
    pub memory_pointers: String,
    /// v1 `_held`: the emissions made inside an open `_atomic` window, flushed
    /// when it commits. A boxed emission is v1's `partial(broadcast_as, …)`.
    pub pending: Option<(std::thread::ThreadId, EmissionQueue)>,
    pub result_text: String,
    pub crash: Option<String>,
}

impl TurnState {
    /// v1 `MessageProcessor.__init__`.
    pub fn new(config: TurnConfig, turn_id: i64, raw_input: String, metadata: Metadata) -> Self {
        let trigger_channel = metadata.trigger_channel();
        let trigger_turn_id = metadata.trigger_turn_id();
        Self {
            channel: config.channel.clone(),
            turn_id,
            forked: turn_id != -1,
            raw_input,
            metadata,
            config,
            uid: None,
            current_transcript_id: None,
            execution: None,
            agent: None,
            previous_turn_id: None,
            active_tools: Vec::new(),
            thinking_level: "low".to_string(),
            thinking_override: None,
            provider_id: None,
            turn_compacted_call_id: None,
            seeding_turn_zero: false,
            placed_attachments: Vec::new(),
            trigger_channel,
            trigger_turn_id,
            text_emissions: HashMap::new(),
            model_steps: 0,
            empty_completions: 0,
            system: String::new(),
            conversation: Vec::new(),
            idle_since_nudge: false,
            context_limit_hits: 0,
            context_occupied: None,
            last_response: None,
            compaction_tokens_saved: None,
            consumed_through: 0,
            consumed_joins: HashMap::new(),
            waiting_reminder: String::new(),
            memory_pointers: String::new(),
            pending: None,
            shown: HashMap::new(),
            previous_context_size: 0.0,
            result_text: String::new(),
            crash: None,
        }
    }

    /// v1 `fork_view`.
    pub fn fork_view(&self) -> bool {
        self.forked || self.channel == CHANNEL_USER
    }

    /// v1 `history_turn_id`.
    pub fn history_turn_id(&self) -> i64 {
        self.trigger_turn_id.unwrap_or(self.turn_id)
    }

    /// v1 `origin`.
    pub fn origin(&self) -> Option<Map<String, Value>> {
        if let Some(inherited) = self.metadata.origin() {
            return Some(inherited);
        }
        if self.config.broadcasts_state && self.turn_id != -1 {
            let mut origin = Map::new();
            origin.insert(
                "type".to_string(),
                Value::String(self.config.type_value()?.to_string()),
            );
            origin.insert("thread_id".to_string(), Value::from(self.turn_id));
            return Some(origin);
        }
        None
    }
}

/// What the drive thread ends up knowing about the turn: v1's `mp.execution`,
/// `mp.agent` and `mp._result_text` read after the thread joined.
#[derive(Clone, Debug)]
pub struct TurnOutcome {
    pub text: String,
    pub state: TurnExecutionState,
    pub execution: Option<TurnExecution>,
    pub agent: Option<Agent>,
    pub failure: Option<TurnFailure>,
}

/// v1's `_thread`: the caller keeps a handle, the loop runs on its own thread,
/// and `result()` joins it.
#[derive(Debug)]
pub struct Drive {
    outcome: std::sync::OnceLock<TurnOutcome>,
    join: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drive {
    fn new() -> Self {
        Self {
            outcome: std::sync::OnceLock::new(),
            join: std::sync::Mutex::new(None),
        }
    }

    /// v1 `_start`'s other half: the drive thread's handle, so `result()` can
    /// join the thread the way v1's `self._thread.join()` does. A poisoned lock
    /// still hands back its slot — v1's thread object is never poisoned.
    fn hold_join(&self, join: std::thread::JoinHandle<()>) {
        let mut slot = self
            .join
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = Some(join);
    }

    /// v1 `_drive`'s assignment of the finished turn's outcome.
    fn record(&self, outcome: TurnOutcome) {
        let _ = self.outcome.set(outcome);
    }
}

/// v1 `MessageProcessor` as the outside sees it once the turn has started.
#[derive(Clone, Debug)]
pub struct TurnHandle {
    pub turn_id: i64,
    pub channel: String,
    pub agent: Option<Agent>,
    pub execution: Option<TurnExecution>,
    drive: Arc<Drive>,
}

impl TurnHandle {
    /// v1 `MessageProcessor.result()` — join the drive thread, then the text.
    pub fn result(&self) -> String {
        if let Some(handle) = self.drive_join() {
            let _ = handle.join();
        }
        self.outcome().text.clone()
    }

    /// v1 `child.execution.state == TurnExecution.CANCELLED`.
    pub fn was_cancelled(&self) -> bool {
        self.outcome().state == TurnExecutionState::Cancelled
    }

    fn drive_join(&self) -> Option<std::thread::JoinHandle<()>> {
        let mut slot = self.drive.join.lock().ok()?;
        slot.take()
    }

    fn outcome(&self) -> TurnOutcome {
        if let Some(outcome) = self.drive.outcome.get() {
            return outcome.clone();
        }
        // The drive thread fills this before it exits; waiting on the join is
        // v1's `thread.join()`, so the value is there unless the thread died.
        if let Some(handle) = self.drive_join() {
            let _ = handle.join();
        }
        self.drive.outcome.get().cloned().unwrap_or(TurnOutcome {
            text: String::new(),
            state: TurnExecutionState::Crashed,
            execution: None,
            agent: None,
            failure: None,
        })
    }
}

/// v1 `MessageProcessor.deliver`'s keyword arguments.
#[derive(Clone, Debug, Default)]
pub struct Delivery {
    pub role: String,
    /// v1 `deliver`'s first positional argument: the text to deliver.
    pub content: String,
    pub thread_id: i64,
    pub files: Vec<String>,
    pub tool_call_id: Option<i64>,
    pub origin: Option<Map<String, Value>>,
    pub response_id: Option<i64>,
    /// v1's `wait=True` overload: park a waiter and block for the turn it opens.
    pub wait: bool,
}

/// One turn: the state plus the two collaborators v1 builds around it — the
/// services (ports, `Mesh`) and the tool roster (`Registry`).
pub struct Turn {
    pub mesh: Arc<super::mesh::Mesh>,
    pub registry: Registry,
    pub state: TurnState,
    /// v1 `_follow_ons`: the calls an ability asked the loop to make next.
    pub follow_ons: std::collections::VecDeque<(String, serde_json::Value)>,
}

impl Turn {
    pub fn new(mesh: Arc<super::mesh::Mesh>, registry: Registry, state: TurnState) -> Self {
        Self {
            mesh,
            registry,
            state,
            follow_ons: std::collections::VecDeque::new(),
        }
    }

    // ---------------------------------------------------------------- signals

    /// v1 `push_websocket` — `broadcast_as` decides the audience, `_send` decides
    /// whether the emission waits for the open `_atomic` window.
    pub fn push_websocket(
        &mut self,
        signal: impl Fn(&Arc<dyn super::mesh::Broadcaster>, &EmitTarget) + Send + Sync + 'static,
    ) {
        let Some(broadcaster) = self.mesh.broadcast.clone() else {
            return;
        };
        let Some(target) = broadcast_target(&self.state.channel, &self.state.config) else {
            return;
        };
        self.send(Box::new(move || signal(&broadcaster, &target)));
    }

    /// v1 `announce` — always to everyone (`Websocket.broadcast(instance)`).
    pub fn announce(
        &mut self,
        signal: impl Fn(&Arc<dyn super::mesh::Broadcaster>, &EmitTarget) + Send + Sync + 'static,
    ) {
        let Some(broadcaster) = self.mesh.broadcast.clone() else {
            return;
        };
        self.send(Box::new(move || signal(&broadcaster, &EmitTarget::Global)));
    }

    /// v1 `_send`: an emission made inside this thread's `_atomic` window waits
    /// for it to commit; anything else goes now.
    fn send(&mut self, emit: Box<dyn Fn() + Send + Sync>) {
        let same_thread = self
            .state
            .pending
            .as_ref()
            .is_some_and(|(id, _)| *id == std::thread::current().id());
        if same_thread {
            if let Some((_, queue)) = self.state.pending.as_mut() {
                queue.push(emit);
            }
            return;
        }
        emit();
    }

    /// v1 `_atomic`: hold the emissions, run the work inside a DB window, commit,
    /// then let the emissions go.
    pub fn atomic<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        let guard = self.mesh.window();
        self.state.pending = Some((std::thread::current().id(), EmissionQueue::default()));
        let outcome = work(self);
        if let Some(guard) = guard {
            guard.commit();
        }
        let flushed = self.state.pending.take().map(|(_, queue)| queue);
        if let Some(queue) = flushed {
            for emit in queue {
                emit();
            }
        }
        outcome
    }

    // ------------------------------------------------------------- the drive

    /// v1 `_drive`, the drive thread's body: setup, then `_step()` until a step
    /// settles; the exception arms become the `Result` this returns.
    pub fn drive(&mut self) -> TurnOutcome {
        let answer = match self.run() {
            Ok(text) => {
                self.post_turn();
                text
            }
            Err(TurnFailure::Cancelled) => {
                self.finish(TurnExecutionState::Cancelled, None);
                String::new()
            }
            Err(failure) => {
                let reason = failure.stop_reason();
                self.state.crash = Some(reason.clone());
                self.finish(TurnExecutionState::Crashed, Some(&reason));
                String::new()
            }
        };
        self.close_browser_tab();
        self.report_to_caller(&answer);
        TurnOutcome {
            text: answer,
            state: self
                .state
                .execution
                .as_ref()
                .map(|row| row.state)
                .unwrap_or(TurnExecutionState::Completed),
            execution: self.state.execution.clone(),
            agent: self.state.agent.clone(),
            failure: None,
        }
    }

    /// v1 `_drive`'s `try` block: the `_step()` recursion, which is a `loop` here.
    fn run(&mut self) -> Result<String, TurnFailure> {
        self.mesh.require_core()?;
        self.setup()?;
        let mut response = self.step()?;
        loop {
            if self.settle(&mut response)? {
                return Ok(response.text.clone());
            }
            response = self.step()?;
        }
    }

    /// v1 `MessageProcessor.turn_execution_service.open()`: the execution row
    /// that is open while the turn runs, and the signal that says it is.
    pub fn open_execution(&mut self) -> Result<(), TurnFailure> {
        let ledger = self.mesh.ledger_rc()?;
        let row = ledger.open(
            &self.state.channel,
            self.state.config.type_value(),
            self.state.turn_id,
            self.state.uid,
        );
        if let Some(row) = row.clone() {
            self.push_websocket(move |b, to| b.execution(to, &row));
        }
        self.state.execution = row;
        Ok(())
    }

    /// v1 `_start`: the turn's id into its metadata, then the drive thread. The
    /// `Turn` moves into the thread — v1's `Thread(target=self._drive)` shares the
    /// object instead, which Rust cannot do, so the finished state comes back
    /// through `Drive`'s `OnceLock` (see the fork log).
    pub fn start(self) -> TurnHandle {
        let drive = Arc::new(Drive::new());
        let turn_id = self.state.turn_id;
        let handle = TurnHandle {
            turn_id,
            channel: self.state.channel.clone(),
            agent: self.state.agent.clone(),
            execution: self.state.execution.clone(),
            drive: Arc::clone(&drive),
        };
        let shared = Arc::clone(&drive);
        let join = std::thread::Builder::new()
            .name(format!("turn-{turn_id}"))
            .spawn(move || {
                let mut turn = self;
                let outcome = turn.drive();
                shared.record(outcome);
            })
            .unwrap_or_else(|error| panic!("the drive thread for turn {turn_id}: {error}"));
        drive.hold_join(join);
        handle
    }

    /// v1 `_step`. The two recursive tail calls (`empty completion → _step()` and
    /// the tail `_step()`) are `continue`s; everything else returns.
    pub fn step(&mut self) -> Result<ProviderResponse, TurnFailure> {
        loop {
            let mut response = self.send_fitting()?;
            self.state.last_response = Some(response.clone());
            self.record_context_size(&response)?;
            let calls = response.calls();
            if calls.is_empty() {
                if response.text.trim().is_empty() && self.state.model_steps == 0 {
                    self.capture_thinking_trace(&response);
                    self.state.empty_completions += 1;
                    if self.state.empty_completions > EMPTY_COMPLETION_STEER_LIMIT {
                        return Err(TurnFailure::EmptyCompletionLoop(format!(
                            "turn {}: model returned {} empty completions (no text, no tool calls) \
                             — refusing to settle an unanswered turn",
                            self.state.turn_id, self.state.empty_completions
                        )));
                    }
                    // v1 warns "empty completion n/limit — steering a retry".
                    let steer = match response.thinking_block.as_deref() {
                        Some(trace) if !trace.trim().is_empty() => {
                            format!("[thinking]{trace}[end_thinking]\n\n{EMPTY_COMPLETION_STEER}")
                        }
                        _ => EMPTY_COMPLETION_STEER.to_string(),
                    };
                    self.append(&steer);
                    continue;
                }
                self.append_reply(&response, response.text.clone());
                return Ok(response);
            }
            response.text = without_echoed_calls(&response.text, &calls);
            self.state.model_steps += 1;
            if let Some(max_steps) = self.state.config.max_steps
                && self.state.model_steps > max_steps
            {
                return Err(TurnFailure::StepCapExceeded(format!(
                    "turn {} exceeded max_steps={max_steps}",
                    self.state.turn_id
                )));
            }
            self.guard_runaway(&response.text)?;
            self.store(&response.text, false)?;
            self.capture_thinking_trace(&response);
            self.append_reply(&response, response.text.clone());
            self.dispatch_tools(&calls)?;
            if self.closes_plan(&response.text, &calls)? {
                return Ok(response);
            }
            if calls.iter().any(|call| call.name != PLAN_TOOL) {
                self.state.idle_since_nudge = false;
            }
            self.track_growth(&response)?;
        }
    }

    /// v1 `_settle` — inside one `_atomic` window, close or nudge the turn. v1
    /// keeps `nudge` and `formatted` as locals that outlive the `with`; Rust
    /// returns them from the window, which is the same scope made visible.
    pub fn settle(&mut self, response: &mut ProviderResponse) -> Result<bool, TurnFailure> {
        let (nudged, formatted) = self.atomic(|turn| -> Result<(bool, String), TurnFailure> {
            if turn.should_stop()? {
                return Err(TurnFailure::Cancelled);
            }
            let nudge = turn.owes_nudge()? && !turn.blocks_waiting()?;
            let formatted = if response.calls().is_empty() {
                let stored = turn.store(&response.text.clone(), !nudge)?;
                turn.capture_thinking_trace(response);
                stored
            } else {
                let formatted = turn.format(&response.text.clone());
                if !nudge && !turn.state.config.skip_transcript {
                    let transcripts = turn.mesh.require_transcripts()?;
                    let row = turn.state.current_transcript_id.ok_or_else(|| {
                        TurnFailure::other("settle found no transcript row to settle")
                    })?;
                    transcripts.settle(row);
                }
                formatted
            };
            if nudge {
                let transcripts = turn.mesh.require_transcripts()?;
                transcripts.append_input(
                    &turn.state.config,
                    &turn.state.channel,
                    turn.state.turn_id,
                    PLAN_NUDGE,
                    None,
                    true,
                );
                turn.state.idle_since_nudge = true;
            } else {
                let execution = turn.state.execution.clone().ok_or_else(|| {
                    TurnFailure::other("the turn's execution could not be closed")
                })?;
                let ledger = turn.mesh.require_ledger()?;
                let closed = ledger.close(execution.id, TurnExecutionState::Completed, None);
                if closed.is_none() && turn.state.execution.is_some() {
                    return Err(TurnFailure::other(
                        "the turn's execution could not be closed",
                    ));
                }
                turn.state.execution = closed.or(Some(execution));
            }
            Ok((nudge, formatted))
        })?;
        if nudged {
            self.consume_joined()?;
            return Ok(false);
        }
        self.state.result_text = formatted;
        Ok(true)
    }

    /// v1 `_closes_plan`.
    pub fn closes_plan(&self, text: &str, calls: &[ToolCallEnvelope]) -> Result<bool, TurnFailure> {
        if text.trim().is_empty() {
            return Ok(false);
        }
        let Some(uid) = self.state.uid else {
            return Ok(false);
        };
        if calls.iter().any(|call| {
            call.name != PLAN_TOOL
                || !matches!(
                    call.input
                        .get(super::ability::ACT_SUMMARY)
                        .and_then(Value::as_str),
                    Some("update") | Some("advance")
                )
        }) {
            return Ok(false);
        }
        let plans = self.mesh.require_plans()?;
        let tasks = plans.for_transcript(uid);
        Ok(!tasks.is_empty() && tasks.iter().all(|task| task.status.is_closed()))
    }

    /// v1 `_owes_nudge`.
    pub fn owes_nudge(&self) -> Result<bool, TurnFailure> {
        if !super::mesh::plans(&self.state.config) || self.state.idle_since_nudge {
            return Ok(false);
        }
        let Some(uid) = self.state.uid else {
            return Ok(false);
        };
        let plans = self.mesh.require_plans()?;
        if plans
            .for_transcript(uid)
            .iter()
            .all(|task| task.status.is_closed())
        {
            return Ok(false);
        }
        let agents = self.mesh.require_agents()?;
        let calls = self.mesh.require_tool_calls()?;
        if super::mesh::awaits_reply(
            agents.as_ref(),
            calls.as_ref(),
            &self.state.channel,
            self.state.turn_id,
        ) {
            return Ok(false);
        }
        Ok(!super::mesh::ended_on_message_parent(
            calls.as_ref(),
            &self.state.channel,
            self.state.turn_id,
        ))
    }

    /// v1 `_blocks_waiting`.
    pub fn blocks_waiting(&self) -> Result<bool, TurnFailure> {
        let lane = if self.state.config.type_value().is_some() {
            self.state.turn_id
        } else {
            0
        };
        Ok(self
            .mesh
            .require_queue()?
            .oldest(&self.state.channel, lane)
            .is_some())
    }

    /// v1 `_guard_runaway`.
    pub fn guard_runaway(&mut self, text: &str) -> Result<(), TurnFailure> {
        let stripped = text.trim();
        if stripped.is_empty() {
            return Ok(());
        }
        let count = self
            .state
            .text_emissions
            .entry(stripped.to_string())
            .or_insert(0);
        *count += 1;
        if *count >= RUNAWAY_TEXT_LIMIT {
            return Err(TurnFailure::RunAwayLoop(format!(
                "turn {}: identical response text emitted {count} times — the model is looping",
                self.state.turn_id
            )));
        }
        Ok(())
    }

    // ------------------------------------------------------------- follow-ons

    /// v1 `queue_follow_on`.
    pub fn queue_follow_on(&mut self, name: &str, params: Value) {
        self.follow_ons.push_back((name.to_string(), params));
    }

    /// v1 `_run_follow_ons`.
    pub fn run_follow_ons(&mut self) -> Result<(), TurnFailure> {
        while !self.follow_ons.is_empty() {
            let (name, params) = match self.follow_ons.pop_front() {
                Some(pair) => pair,
                None => break,
            };
            let rendered = self.dispatch_call(&name, params.clone(), None)?;
            if self.state.conversation.is_empty() {
                continue;
            }
            let call_id = Self::next_call_id(&name);
            self.append_assistant_call(&call_id, &name, &params);
            self.append_tool_result(&call_id, &name, &rendered);
        }
        Ok(())
    }

    /// v1 `_dispatch_tools`.
    pub fn dispatch_tools(&mut self, calls: &[ToolCallEnvelope]) -> Result<(), TurnFailure> {
        for call in calls {
            if self.should_stop()? {
                return Err(TurnFailure::Cancelled);
            }
            let rendered =
                self.dispatch_model_call(&call.name, Value::Object(call.input.clone()))?;
            self.append_tool_result(&call.id, &call.name, &rendered);
        }
        self.run_follow_ons()
    }

    // ------------------------------------------------------------- post-turn

    /// v1 `_post_turn` — the after-the-answer work, which never fails the turn.
    pub fn post_turn(&mut self) {
        if self.state.config.role != "user" {
            return;
        }
        self.maybe_fire_gist();
        if self.state.channel == CHANNEL_USER {
            self.voice_presynthesis();
        }
    }

    /// v1 `_report_to_caller` — `abilities/_delegate.py:reply_to_caller`.
    fn report_to_caller(&mut self, answer: &str) {
        let Ok(agents) = self.mesh.require_agents() else {
            return;
        };
        let Ok(calls) = self.mesh.require_tool_calls() else {
            return;
        };
        let Ok(transcripts) = self.mesh.require_transcripts() else {
            return;
        };
        let _ = super::delegate::reply_to_caller(
            &self.mesh,
            agents.as_ref(),
            calls.as_ref(),
            transcripts.as_ref(),
            &self.state.channel,
            self.state.turn_id,
            answer,
        );
    }

    /// v1 `_close_browser_tab`.
    fn close_browser_tab(&mut self) {
        if let (Some(browser), Some(uid)) = (self.mesh.browser_tab(), self.state.uid) {
            browser.close_session(uid);
        }
    }

    /// v1 `_voice_presynthesis`.
    fn voice_presynthesis(&mut self) {
        let Some(synth) = self.mesh.speech() else {
            return;
        };
        if let Some(settle_id) = self.state.current_transcript_id {
            synth.synthesize_settled(settle_id);
        }
    }

    /// v1 `_maybe_fire_gist`.
    fn maybe_fire_gist(&mut self) {
        let Some(gist) = self.mesh.gists() else {
            return;
        };
        let channel = self.state.channel.clone();
        let turn_id = self.state.turn_id;
        let kind = self.state.config.type_value().map(str::to_string);
        if gist.bulk_get(&channel, &[turn_id]) {
            return;
        }
        gist.maybe_ingest(&channel, turn_id, kind.as_deref());
    }

    /// v1 `_offer_replying_tools`.
    pub fn offer_replying_tools(&mut self, rows: &[Transcript]) -> Result<(), TurnFailure> {
        if !self.replies_late() {
            return Ok(());
        }
        let calls = self.mesh.require_tool_calls()?;
        for row in rows {
            let Some(link) = row.tool_call_id.as_deref() else {
                continue;
            };
            if !link.bytes().all(|byte| byte.is_ascii_digit()) {
                continue;
            }
            let Ok(id) = link.parse::<i64>() else {
                continue;
            };
            let Some(call) = calls.get(id) else {
                continue;
            };
            for name in super::delegate::replying_tools(
                self.mesh.delegate(&call.tool_name),
                &call.tool_name,
            ) {
                if !self.state.active_tools.contains(&name) {
                    self.state.active_tools.push(name);
                }
            }
        }
        Ok(())
    }

    fn replies_late(&self) -> bool {
        super::delegate::replies_late(self.state.config.kind)
    }

    // ----------------------------------------------------------------- misc

    /// v1 `_format`.
    pub fn format(&self, text: &str) -> String {
        if self.state.config.renders_html {
            // `services/markup.py` (167 lines: markdown_to_html + sanitize) is its
            // own pass; the loop asks for the rendered text, never re-implements it.
            return text.to_string();
        }
        text.to_string()
    }

    /// v1 `turn_execution_service.should_stop()`.
    pub fn should_stop(&self) -> Result<bool, TurnFailure> {
        let Some(execution) = self.state.execution.as_ref() else {
            return Ok(false);
        };
        Ok(self.mesh.require_ledger()?.cancel_requested(execution.id))
    }

    /// v1 `turn_execution_service.finish(state, stop_reason)`.
    pub fn finish(&mut self, state: TurnExecutionState, stop_reason: Option<&str>) {
        let Some(ledger) = self.mesh.ledger.clone() else {
            return;
        };
        let current = self.state.execution.clone();
        let Some(current) = current else {
            self.end_agent_without_row(state);
            return;
        };
        let response_id = self.response_id(state);
        let closed = ledger.close(current.id, state, stop_reason);
        if closed.is_none() {
            self.state.execution = ledger.by_id(current.id);
            return;
        }
        let agent = ledger.end_agent(&current.channel, current.turn_id, state, response_id);
        self.state.execution = closed;
        let row = self.state.execution.clone();
        self.push_websocket(move |b, to| {
            if let (EmitTarget::Global, Some(row)) = (to, row.as_ref()) {
                b.execution(to, row);
            }
        });
        if let Some(agent) = agent {
            self.announce(move |b, to| b.agent(to, &agent));
        }
    }

    /// v1 `TurnExecutionService._response_id`.
    fn response_id(&self, state: TurnExecutionState) -> Option<i64> {
        if state == TurnExecutionState::Completed {
            return self.state.current_transcript_id;
        }
        self.mesh
            .transcripts
            .as_ref()
            .and_then(|t| t.last_id(&self.state.channel, self.state.turn_id))
    }

    /// v1 `TurnExecutionService._end_agent_without_row`.
    fn end_agent_without_row(&mut self, state: TurnExecutionState) {
        let Some(agent) = self.state.agent.clone() else {
            return;
        };
        let Some(ledger) = self.mesh.ledger.clone() else {
            return;
        };
        let response_id = self.response_id(state);
        let Some(ended) =
            ledger.end_agent(&self.state.channel, self.state.turn_id, state, response_id)
        else {
            return;
        };
        let _ = agent;
        self.announce(move |b, to| b.agent(to, &ended));
    }

    /// v1 `_without_echoed_calls` + `_ECHOED_CALL`. v1 compiles `^\[(\w+)\] \{`;
    /// the shape is hand-checked here because v2 pulls no regex crate.
    pub fn provider_type(&self) -> super::mesh::ProviderKind {
        if self.state.config.uses_vision_provider {
            super::mesh::ProviderKind::Vision
        } else if self.state.config.uses_delegate_provider {
            super::mesh::ProviderKind::Delegate
        } else {
            super::mesh::ProviderKind::Chat
        }
    }
}

/// v1 `_ECHOED_CALL` + `_without_echoed_calls`: drop the lines where the model
/// typed the call it also made natively, `[name] {…}`.
/// The emissions a thread's open `_atomic` window holds. Not a `Vec<Box<dyn
/// Fn>>` on the state: v1's window is a plain list, but Rust needs the state to
/// stay `Clone + Debug` for the handle, so the queue is a newtype that clones
/// the shared emissions and prints only how many it holds.
#[derive(Clone, Default)]
pub struct EmissionQueue(Vec<std::sync::Arc<dyn Fn() + Send + Sync>>);

impl EmissionQueue {
    pub fn push(&mut self, emit: Box<dyn Fn() + Send + Sync>) {
        self.0.push(std::sync::Arc::from(emit));
    }

    pub fn drain(&mut self) -> Vec<std::sync::Arc<dyn Fn() + Send + Sync>> {
        std::mem::take(&mut self.0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The flush at the end of an `_atomic` window walks the held emissions once.
impl IntoIterator for EmissionQueue {
    type Item = std::sync::Arc<dyn Fn() + Send + Sync>;
    type IntoIter = std::vec::IntoIter<std::sync::Arc<dyn Fn() + Send + Sync>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl std::fmt::Debug for EmissionQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EmissionQueue({} held)", self.0.len())
    }
}

pub fn without_echoed_calls(text: &str, calls: &[ToolCallEnvelope]) -> String {
    let names: Vec<&str> = calls.iter().map(|call| call.name.as_str()).collect();
    let lines: Vec<&str> = text.lines().collect();
    let kept: Vec<&str> = lines
        .iter()
        .filter(|line| {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix('[') else {
                return true;
            };
            let Some(close) = rest.find("] {") else {
                return true;
            };
            let name = &rest[..close];
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return true;
            }
            !names.contains(&name)
        })
        .copied()
        .collect();
    if kept.len() == lines.len() {
        return text.to_string();
    }
    kept.join("\n").trim().to_string()
}

impl Default for TurnState {
    fn default() -> Self {
        Self::new(
            TurnConfig::default(),
            -1,
            String::new(),
            Metadata::default(),
        )
    }
}

/// v1's `ToolResult` status test, spelled once here.
pub fn is_error(result: &ToolResult) -> bool {
    result.status == Status::Error
}
