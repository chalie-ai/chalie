// v1: `backend/controllers/message_processor.py` at tip 3e356f5d, 634-927 — the
// send half of the step loop: `_record_context_size` 634, `_track_growth` 652,
// `_recover_context` 693, `_compact_thread` 734, `_send_fitting` 755,
// `_send_with_retry` 825, `_hold_resend_pause` 859, `_build_request` 869,
// `_build_messages` 895, `_append_reply` 914 and `_append` 924. Wave 2 of
// plan/turn-loop-waves.md.
//
// These are `impl Turn` methods in their own file rather than a separate
// object: every one of them reads and writes the turn's own counters
// (`_context_limit_hits`, `_context_occupied`, `_conversation`, `_system`),
// which is fork row 11 — v1's `ProviderService`-shaped helper classes hold `mp`
// for exactly this reason, and a port would only move the cycle.
//
// The retry ladder is real, including the stop-polling inside a pause: v1 waits
// for `_TurnCancelled` on every resend, so a cancel lands within
// `RETRY_STOP_POLL_S` rather than after a full 512-second back-off.

use serde_json::{Map, Value, json};

use super::mesh::{ProviderRequest, ProviderResponse};
use super::turn::{
    CONTEXT_LIMIT_RECOVERY_LIMIT, EMPTY_COMPLETION_STEER, PROVIDER_RETRY_WAITS_S,
    RETRY_STOP_POLL_S, STEP_COMPACTION_AT, Turn,
};
use super::turn_error::{ContextLimit, ProviderFault, TurnFailure};

/// v1 `_build_messages`' first-message shape: the compaction checkpoint wrapped
/// around the user prompt, plus the memory pointers, plus the image if any.
fn first_message(checkpoint: String, pointers: &str, image: Option<Value>) -> Value {
    let mut message = Map::new();
    message.insert("role".to_string(), json!("user"));
    message.insert(
        "content".to_string(),
        json!(format!("{checkpoint}{pointers}")),
    );
    if let Some(image) = image {
        message.insert("image".to_string(), image);
    }
    Value::Object(message)
}

impl Turn {
    /// v1 `_send_fitting`. The loop here, not a recursion, and the recovery
    /// counter is the turn's: three context-limit hits in a row let the error
    /// out, one successful send resets it.
    pub fn send_fitting(&mut self) -> Result<ProviderResponse, TurnFailure> {
        loop {
            if self.should_stop()? {
                return Err(TurnFailure::Cancelled);
            }
            let request = self.build_request()?;
            match self.send_with_retry(&request) {
                Ok(response) => {
                    if self.should_stop()? {
                        return Err(TurnFailure::Cancelled);
                    }
                    self.state.context_limit_hits = 0;
                    return Ok(response);
                }
                Err(TurnFailure::ContextLimit(limit)) => {
                    self.state.context_limit_hits += 1;
                    if self.state.context_limit_hits > CONTEXT_LIMIT_RECOVERY_LIMIT {
                        return Err(TurnFailure::ContextLimit(limit));
                    }
                    self.recover_context(&limit)?;
                    self.state.context_occupied = None;
                }
                Err(other) => return Err(other),
            }
        }
    }

    /// v1 `_send_with_retry`: one try plus `PROVIDER_RETRY_WAITS_S` resends.
    /// A context limit and a provider timeout are never retried here — the
    /// first is recovered around in `send_fitting`, the second is the
    /// provider's own answer.
    pub fn send_with_retry(
        &mut self,
        request: &ProviderRequest,
    ) -> Result<ProviderResponse, TurnFailure> {
        let attempts = 1 + PROVIDER_RETRY_WAITS_S.len() as i64;
        let mut last: Option<TurnFailure> = None;
        for attempt in 1..=attempts {
            match self.mesh.require_model()?.send(request) {
                Ok(response) => return Ok(response),
                Err(fault) if fault.is_never_resent() => return Err(fault),
                Err(fault) => {
                    if self.mesh.require_model()?.is_aborted() || self.should_stop()? {
                        return Err(TurnFailure::Cancelled);
                    }
                    last = Some(fault);
                    if attempt == attempts {
                        break;
                    }
                    let wait = PROVIDER_RETRY_WAITS_S[(attempt - 1) as usize];
                    self.mesh.require_model()?.emit_retry(
                        attempt + 1,
                        attempts,
                        "The AI provider had a problem — retrying…",
                    );
                    if self.hold_resend_pause(wait)? {
                        return Err(TurnFailure::Cancelled);
                    }
                }
            }
        }
        let provider = match last {
            Some(TurnFailure::Provider(fault)) => fault.provider,
            _ => String::new(),
        };
        Err(TurnFailure::Provider(ProviderFault {
            message: TurnFailure::RETRIES_EXHAUSTED_MESSAGE.to_string(),
            response_code: 0,
            provider,
        }))
    }

    /// v1 `_hold_resend_pause`: the back-off is polled, never slept through.
    pub fn hold_resend_pause(&mut self, seconds: f64) -> Result<bool, TurnFailure> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs_f64(seconds);
        loop {
            if self.should_stop()? {
                return Ok(true);
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Ok(false);
            }
            std::thread::sleep(std::time::Duration::from_secs_f64(
                remaining.as_secs_f64().min(RETRY_STOP_POLL_S),
            ));
        }
    }

    /// v1 `_build_request`. The tool list comes from the registry the turn was
    /// built with; the system prompt is rebuilt only when the conversation is
    /// empty, which is what makes the cache prefix stable across steps.
    pub fn build_request(&mut self) -> Result<ProviderRequest, TurnFailure> {
        let tools = match self.mesh.mcp.as_ref() {
            Some(mcp) => self
                .registry
                .build_tools(&self.state.active_tools, mcp.as_ref()),
            None => Vec::new(),
        };
        let resolved = self
            .mesh
            .require_model()?
            .resolve_thinking_mode(&self.state.config);
        let level =
            super::mesh::ThinkingLevel::parse(&resolved).unwrap_or(super::mesh::ThinkingLevel::Low);
        if self.state.conversation.is_empty() {
            self.state.system = self
                .mesh
                .require_prompts()?
                .system_prompt(&self.state.config);
        }
        let messages = self.build_messages()?;
        Ok(ProviderRequest {
            system: self.state.system.clone(),
            messages,
            kind: self.provider_type(),
            tools: (!tools.is_empty()).then_some(tools),
            thinking_mode: level,
            format: "text".to_string(),
            cache_prefix: true,
            max_tokens: None,
            context_window: None,
        })
    }

    /// v1 `_build_messages`: the conversation once it exists; before that the
    /// compaction checkpoint around the user prompt, which becomes the only
    /// message and stays the anchor `recover_context` rebuilds against.
    pub fn build_messages(&mut self) -> Result<Vec<Value>, TurnFailure> {
        if !self.state.conversation.is_empty() {
            return Ok(self.state.conversation.clone());
        }
        let prompts = self.mesh.require_prompts()?;
        let checkpoint = self.mesh.require_compactions()?.checkpoint(
            &self.state.channel,
            &prompts.user_prompt(
                &self.state.config,
                &self.state.channel,
                self.state.turn_id,
                &self.state.raw_input,
            ),
        );
        let image = prompts.image(&self.state.config);
        self.state.memory_pointers = prompts.memory_pointers(&self.state.config);
        Ok(vec![first_message(
            checkpoint,
            &self.state.memory_pointers.clone(),
            image,
        )])
    }

    /// v1 `_recover_context`: fold the turn first, and only compact the thread
    /// when there is history to compact. Nothing to fold and nothing to read is
    /// let out — the turn dies with the limit rather than spinning.
    pub fn recover_context(&mut self, limit: &ContextLimit) -> Result<(), TurnFailure> {
        if self
            .mesh
            .require_compactions()?
            .foldable_calls(&self.state.channel, self.state.turn_id)
        {
            let rendered = self.dispatch_call(
                super::mesh::TURN_COMPACTION_TOOL,
                json!({"act_summary": "Compacting this turn"}),
                None,
            )?;
            if rendered.starts_with(&format!(
                "[{}(status=error",
                super::mesh::TURN_COMPACTION_TOOL
            )) {
                return Err(TurnFailure::other(format!(
                    "turn compaction failed on turn {} channel={}: {}",
                    self.state.turn_id,
                    self.state.channel,
                    rendered.trim()
                )));
            }
            if !self.state.conversation.is_empty() {
                let first = self.state.conversation.remove(0);
                let users: Vec<Value> = self
                    .state
                    .conversation
                    .iter()
                    .filter(|message| message.get("role").and_then(Value::as_str) == Some("user"))
                    .cloned()
                    .collect();
                let name = super::mesh::TURN_COMPACTION_TOOL;
                self.state.conversation = vec![
                    first,
                    json!({"role": "assistant", "content": "", "tool_calls": [
                        {"id": name, "name": name, "input": {}}
                    ]}),
                    json!({"role": "tool", "tool_call_id": name, "name": name,
                           "content": rendered}),
                ];
                self.state.conversation.extend(users);
            }
            self.state.turn_compacted_call_id = self
                .mesh
                .require_tool_calls()?
                .by_exchange(&self.state.channel, self.state.turn_id, self.state.uid)
                .iter()
                .map(|call| call.id)
                .max()
                .or(self.state.turn_compacted_call_id);
            return Ok(());
        }
        let history = self
            .mesh
            .require_transcripts()?
            .by_turn(&self.state.channel, self.state.turn_id);
        if history.is_empty() {
            return Err(TurnFailure::ContextLimit(limit.clone()));
        }
        self.compact_thread()?;
        self.state.conversation = Vec::new();
        Ok(())
    }

    /// v1 `_compact_thread`: the signal pair brackets the compaction whether it
    /// succeeds or not, so the client's spinner always gets its stop.
    pub fn compact_thread(&mut self) -> Result<(), TurnFailure> {
        self.state.compaction_tokens_saved = None;
        let turn_id = self.state.turn_id;
        self.push_websocket(move |broadcaster, target| broadcaster.compacting(target, turn_id));
        let name = super::mesh::THREAD_COMPACTION_TOOL;
        let rendered = self.dispatch_call(
            name,
            json!({"act_summary": "Compacting conversation"}),
            None,
        );
        let outcome = match rendered {
            Ok(rendered) => {
                let head = rendered.lines().next().unwrap_or_default();
                if head.starts_with(&format!("[{name}(status=error")) {
                    Err(TurnFailure::other(format!(
                        "thread compaction failed on turn {} channel={}: {}",
                        self.state.turn_id,
                        self.state.channel,
                        rendered.trim()
                    )))
                } else {
                    Ok(())
                }
            }
            Err(failure) => Err(failure),
        };
        let saved = self.state.compaction_tokens_saved;
        let after_id = match saved {
            Some(_) => self
                .mesh
                .require_compactions()
                .ok()
                .and_then(|ledger| ledger.latest(&self.state.channel))
                .and_then(|checkpoint| checkpoint.compacted_up_to_id),
            None => None,
        };
        self.push_websocket(move |broadcaster, target| {
            broadcaster.compacted(target, turn_id, saved, after_id)
        });
        outcome
    }

    /// v1 `_record_context_size` — the ratio of what the send occupied to the
    /// window, onto the turn's thread row and onto the wire.
    pub fn record_context_size(&mut self, response: &ProviderResponse) -> Result<(), TurnFailure> {
        if self.state.config.suppress_history {
            return Ok(());
        }
        let Some(occupied) = response.context_tokens() else {
            return Ok(());
        };
        let window = self
            .mesh
            .require_model()?
            .context_limit(self.provider_type());
        if window == 0 {
            return Ok(());
        }
        let ratio = (occupied as f64 / window as f64).min(1.0);
        let turn_id = self.state.turn_id;
        let stored =
            self.mesh
                .require_threads()?
                .set_context_size(&self.state.channel, turn_id, ratio);
        if !stored {
            // v1 logs the loss and moves on: a turn is not cancelled because
            // its context size had nowhere to go.
            self.state.crash = None;
        }
        self.push_websocket(move |broadcaster, target| {
            broadcaster.context_size(target, turn_id, ratio)
        });
        Ok(())
    }

    /// v1 `_track_growth`: the step-time compaction point, and the growth
    /// margin that says a step wrote more than it should have.
    pub fn track_growth(&mut self, response: &ProviderResponse) -> Result<(), TurnFailure> {
        let Some(occupied) = response.context_tokens() else {
            return Ok(());
        };
        let window = self
            .mesh
            .require_model()?
            .context_limit(self.provider_type());
        if window == 0 {
            return Ok(());
        }
        let previous = self.state.context_occupied;
        self.state.context_occupied = Some(occupied);
        let compact_at = (STEP_COMPACTION_AT * window as f64).round() as i64;
        if occupied >= compact_at {
            self.state.context_occupied = None;
            return self.recover_context(&ContextLimit {
                message: format!(
                    "Context at {occupied} of the {window}-token window, at or over \
                     {:.0}% of it",
                    STEP_COMPACTION_AT * 100.0
                ),
                window,
                measured: occupied,
                provider: String::new(),
                model: String::new(),
            });
        }
        // v1 `_GROWTH_MARGIN_STEPS`: the turn is compacted once the room left in
        // the window is no more than the margin times what one step grew by.
        let Some(previous) = previous else {
            return Ok(());
        };
        let growth = occupied - previous;
        let room = window - occupied;
        if growth <= 0 || room > super::turn::GROWTH_MARGIN_STEPS * growth {
            return Ok(());
        }
        // v1 logs the percentage it is about to compact at; v2 has no logging
        // facade yet (plan/turn-loop-waves.md, W2 residue), so the decision
        // stands on its own here.
        self.state.context_occupied = None;
        self.recover_context(&ContextLimit {
            message: format!(
                "Context at {occupied} of the {window}-token window, growing {growth} tokens a step"
            ),
            window,
            measured: occupied,
            provider: String::new(),
            model: String::new(),
        })
    }

    /// v1 `_append`: a user-role line into the model's conversation — the steer
    /// and the joined-message notices. Not a transcript row.
    pub fn append(&mut self, content: &str) {
        self.state
            .conversation
            .push(json!({"role": "user", "content": content}));
    }

    /// v1 `_append_reply`: the model's own line back into its conversation,
    /// with its tool calls and its native payload. An empty reply with no tool
    /// call is not appended — that is what the steer in `step` is for.
    pub fn append_reply(&mut self, response: &ProviderResponse, text: String) {
        if text.trim().is_empty() && response.tool_calls.as_ref().is_none_or(Vec::is_empty) {
            return;
        }
        let mut message = Map::new();
        message.insert("role".to_string(), json!("assistant"));
        message.insert("content".to_string(), json!(text));
        if let Some(calls) = response.tool_calls.clone() {
            message.insert("tool_calls".to_string(), Value::Array(calls));
        }
        if let Some(native) = &response.native {
            let native = native.clone();
            let provider = response.provider.clone().unwrap_or_default();
            message.insert(
                "native".to_string(),
                json!({"provider": provider, "message": native}),
            );
        }
        self.state.conversation.push(Value::Object(message));
    }

    /// v1's `_EMPTY_COMPLETION_STEER` path, kept here so the steer text lives in
    /// one place: `step` counts the empty completions, this asks for a real one.
    pub fn steer_empty_completion(&mut self) {
        self.append(EMPTY_COMPLETION_STEER);
    }
}
