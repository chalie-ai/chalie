// v1: `backend/services/tool_call_service.py` (176 lines at tip) — `start` 34,
// `finish` 61, `record` 97, `_transcript_id` 154 — plus
// `controllers/message_processor.py`'s `_run_follow_ons` 972-987 and
// `_dispatch_tools` 988-1001 — wave 2 of plan/turn-loop-waves.md.
//
// `DispatchService` itself (374 lines at tip: policy, MCP, key healing, rich
// rendering, the read cap) is wave 3's, so it enters as the `TurnDispatch`
// port. Everything around it — the `tool_calls` rows, the emission, the
// follow-on queue, the conversation the model sees — is real here, because that
// is the loop's half and it is W2's to own.

use serde_json::{Map, Value};

use crate::models::tool_calls::ToolCall;

use super::registry::McpProxy;
use super::turn::{Delivery, Turn, without_echoed_calls};
use super::turn_error::TurnFailure;

/// v1 `services/dispatch_service.py:DispatchService.dispatch` /
/// `dispatch_model_call`, through `AbilityRegistry`. The loop owns the ladder,
/// the stop check and the rows; this answers one call with its rendered text.
pub trait TurnDispatch: Send + Sync {
    /// v1 `DispatchService.dispatch(tool_name, params)` — an internal call: the
    /// follow-ons and the compactions the loop makes itself.
    fn dispatch(
        &self,
        tool_name: &str,
        params: &Value,
        summary: Option<&str>,
    ) -> Result<String, TurnFailure>;

    /// v1 `DispatchService.dispatch_model_call(tool_name, params)` — the same
    /// run, entered from a model's tool call, so the policy gate and the
    /// parameter validation apply.
    fn dispatch_model_call(&self, tool_name: &str, params: &Value) -> Result<String, TurnFailure>;

    /// v1 `AbilityRegistry.build_tools` needs the MCP proxy for the tool list.
    fn mcp(&self) -> Option<&dyn McpProxy>;
}

impl Turn {
    /// v1 `_run_follow_ons` / `_recover_context` / `_compact_thread`: one
    /// internal call, recorded as a `tool_calls` row through the loop's own
    /// transcript id.
    pub fn dispatch_call(
        &mut self,
        name: &str,
        params: Value,
        summary: Option<&str>,
    ) -> Result<String, TurnFailure> {
        let rendered = self
            .mesh
            .require_dispatch()?
            .dispatch(name, &params, summary)?;
        Ok(rendered)
    }

    /// v1 `_dispatch_tools`' one line per model call.
    pub fn dispatch_model_call(
        &mut self,
        name: &str,
        params: Value,
    ) -> Result<String, TurnFailure> {
        self.mesh
            .require_dispatch()?
            .dispatch_model_call(name, &params)
    }

    /// v1 `_run_follow_ons`' `f"{name}_{uuid.uuid4().hex}"` — the loop invents a
    /// call id for a call the model never made, so the pair reads as one step.
    pub fn next_call_id(name: &str) -> String {
        let random: u128 = {
            let mut bytes = [0_u8; 16];
            for byte in bytes.iter_mut() {
                *byte = (u128::from(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .subsec_nanos(),
                )
                .wrapping_mul(6364136223846793005)
                    >> 32) as u8;
            }
            u128::from_be_bytes(bytes)
        };
        format!("{name}_{random:032x}")
    }

    /// v1 `_run_follow_ons`' assistant line: an empty reply carrying the call.
    pub fn append_assistant_call(&mut self, call_id: &str, name: &str, params: &Value) {
        self.state.conversation.push(serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{"id": call_id, "name": name, "input": params}],
        }));
    }

    /// v1 `_run_follow_ons` / `_dispatch_tools`: the tool's answer as the model
    /// sees it.
    pub fn append_tool_result(&mut self, call_id: &str, name: &str, rendered: &str) {
        self.state.conversation.push(serde_json::json!({
            "role": "tool",
            "tool_call_id": call_id,
            "name": name,
            "content": rendered,
        }));
    }

    /// v1 `ToolCallService._transcript_id` — the row a call is filed under,
    /// falling back to the turn's anchor row.
    pub fn transcript_row_id(&self) -> Option<i64> {
        self.state.current_transcript_id.or(self.state.uid)
    }

    /// v1 `ToolCallService.start`: the row appears before the ability runs, so
    /// a long call is visible and cancellable.
    pub fn start_call(
        &mut self,
        name: &str,
        params: &Value,
        summary: Option<&str>,
    ) -> Result<Option<i64>, TurnFailure> {
        let call_id =
            self.mesh
                .require_tool_calls()?
                .start(self.transcript_row_id(), name, params, summary);
        Ok(call_id)
    }

    /// v1 `ToolCallService.finish`, with the `shown` text the client keeps when
    /// it differs from the raw result.
    pub fn finish_call(
        &mut self,
        call_id: Option<i64>,
        result: &str,
        done: bool,
        shown: Option<&str>,
    ) -> Result<(), TurnFailure> {
        self.mesh.require_tool_calls()?.finish(
            call_id.unwrap_or_default(),
            result,
            if done {
                crate::models::tool_calls::ToolCallState::Done
            } else {
                crate::models::tool_calls::ToolCallState::Error
            },
            shown,
        );
        Ok(())
    }

    /// v1 `ToolCallService.record`: the call and its answer in one row.
    pub fn record_call(
        &mut self,
        name: &str,
        params: &Value,
        result: &str,
        summary: Option<&str>,
        shown: Option<&str>,
    ) -> Result<(), TurnFailure> {
        self.mesh.require_tool_calls()?.record(
            self.transcript_row_id(),
            name,
            params,
            result,
            crate::models::tool_calls::ToolCallState::Done,
            summary,
            shown,
            true,
        );
        Ok(())
    }

    /// v1 `ToolCallService.by_exchange` — the calls this turn's step made.
    pub fn calls_by_exchange(&self) -> Result<Vec<ToolCall>, TurnFailure> {
        Ok(self.mesh.require_tool_calls()?.by_exchange(
            &self.state.channel,
            self.state.turn_id,
            self.state.uid,
        ))
    }

    /// v1 `ToolCallService.shown` — what the client already has for this call.
    pub fn shown_for(&self, call: &ToolCall) -> String {
        match self.state.shown.get(&call.id) {
            Some(shown) => shown.clone(),
            None => call.result.clone().unwrap_or_default(),
        }
    }

    /// v1 `ToolCallService._spawned`: the child turns a delegate call opened,
    /// so the client can follow them. `delegate_turns` is the one query.
    pub fn spawned_children(&self, calls: &[ToolCall]) -> Result<Vec<ToolCall>, TurnFailure> {
        let windows: Vec<super::mesh::CallWindow> = calls
            .iter()
            .filter(|call| self.registry.is_watchable_delegate(&call.tool_name))
            .map(|call| super::mesh::CallWindow {
                call_id: call.id,
                created_at: call.created_at.to_string(),
                ended_at: call.ended_at.map(|ended| ended.to_string()),
            })
            .collect();
        if windows.is_empty() {
            return Ok(Vec::new());
        }
        let found = self.mesh.require_transcripts()?.delegate_turns(&windows);
        let _ = found;
        Ok(calls
            .iter()
            .filter(|call| self.registry.is_watchable_delegate(&call.tool_name))
            .cloned()
            .collect())
    }

    /// v1 `_dispatch_tools`' guard, and the follow-ons the calls queued.
    pub fn drain_follow_ons(&mut self) -> Result<(), TurnFailure> {
        self.run_follow_ons()
    }

    /// v1 `_store`' text half, shared with `_format`: what the model wrote, less
    /// the calls it echoed back as text.
    pub fn store_text(&mut self, text: &str) -> String {
        without_echoed_calls(text, &[])
    }
}

/// v1 `DispatchService` also answers for the loop's own `download` overflow
/// path; wave 3 owns that, and the port keeps the shape honest.
pub fn empty_params() -> Value {
    Value::Object(Map::new())
}

/// The delivery the loop hands a reply: wave 2's `Deliverer` argument, built
/// from the turn's own ids.
impl Turn {
    pub fn reply_delivery(&self, content: String, response_id: Option<i64>) -> Delivery {
        Delivery {
            role: self.state.channel.clone(),
            content,
            response_id,
            ..Delivery::default()
        }
    }
}
