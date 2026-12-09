// v1: `backend/services/transcript_service.py` (158 lines) plus the six
// `_store`/`_capture_thinking_trace`/`_format`/`_open_input_row` helpers of
// `controllers/message_processor.py` — wave 2 of plan/turn-loop-waves.md.
//
// v1's `TranscriptService` is constructed with the processor (`__init__(mp)`)
// and reads nothing but the turn's own channel/turn/anchor, which is why it is
// `impl Turn` here rather than a port: the service has no state of its own
// beyond `_shown`, and that lives on `TurnState` too.

use serde_json::Value;

use crate::models::transcript::Transcript;

use super::turn::RUNAWAY_TEXT_LIMIT;
use super::turn::Turn;
use super::turn_error::TurnFailure;

impl Turn {
    /// v1 `TranscriptService.allocate_turn` — `-1` asks the DB for the next
    /// turn number on the channel.
    pub fn allocate_turn(&mut self, requested: Option<i64>) -> Result<i64, TurnFailure> {
        Ok(self
            .mesh
            .require_transcripts()?
            .allocate_turn(requested, &self.state.channel))
    }

    /// v1 `TranscriptService.turn_exists`.
    pub fn turn_exists(&self) -> Result<bool, TurnFailure> {
        Ok(self
            .mesh
            .require_transcripts()?
            .turn_exists(&self.state.channel, self.state.turn_id))
    }

    /// v1 `TranscriptService.anchor_row`: the row this turn hangs its writes on.
    pub fn anchor_row(&self) -> Result<Option<Transcript>, TurnFailure> {
        let Some(id) = self.state.uid else {
            return Ok(None);
        };
        Ok(self.mesh.require_transcripts()?.get(id))
    }

    /// v1 `TranscriptService.turn_rows`.
    pub fn turn_rows(&self) -> Result<Vec<Transcript>, TurnFailure> {
        Ok(self
            .mesh
            .require_transcripts()?
            .by_turn(&self.state.channel, self.state.turn_id))
    }

    /// v1 `_open_input_row` + `TranscriptService.append_input`: the row for what
    /// the model was asked, and the anchor every later write hangs on.
    pub fn open_input_row(&mut self, joined: bool) -> Result<(), TurnFailure> {
        if self.state.config.skip_input_row || self.state.config.skip_transcript {
            return Ok(());
        }
        if self.state.raw_input.trim().is_empty() {
            return Ok(());
        }
        let id = self.mesh.require_transcripts()?.append_input(
            &self.state.config,
            &self.state.channel,
            self.state.turn_id,
            &self.format(&self.state.raw_input),
            None,
            joined,
        );
        self.state.uid = id;
        Ok(())
    }

    /// v1 `_append_reply`' DB half and `TranscriptService.append_assistant`: the
    /// assistant row, unsettled while the model is still working.
    pub fn append_assistant_row(&mut self, text: &str) -> Result<i64, TurnFailure> {
        self.mesh
            .require_transcripts()?
            .append_assistant(
                &self.state.channel,
                self.state.turn_id,
                &self.format(text),
                false,
            )
            .ok_or_else(|| TurnFailure::other("the assistant row was not written"))
    }

    /// v1 `TranscriptService.settle` — the row stops streaming.
    pub fn settle_row(&mut self, row_id: i64) -> Result<(), TurnFailure> {
        self.mesh.require_transcripts()?.settle(row_id);
        Ok(())
    }

    /// v1 `_store`: the answer onto the transcript, settled or not, and the row
    /// id remembered so a thinking trace and a voice render attach to it.
    pub fn store(&mut self, text: &str, settled: bool) -> Result<String, TurnFailure> {
        let formatted = self.format(text);
        if self.state.config.skip_transcript {
            return Ok(formatted);
        }
        let id = self.mesh.require_transcripts()?.append_assistant(
            &self.state.channel,
            self.state.turn_id,
            &formatted,
            settled,
        );
        self.state.current_transcript_id = id;
        Ok(formatted)
    }

    /// v1 `_capture_thinking_trace`: the model's reasoning, filed against the
    /// row it produced — never against the answer that follows it.
    pub fn capture_thinking_trace(&mut self, response: &super::mesh::ProviderResponse) {
        if self.state.config.skip_transcript {
            return;
        }
        let Some(trace) = response.thinking_block.clone() else {
            return;
        };
        let transcript_id = self.state.current_transcript_id.or(self.state.uid);
        let Some(transcript_id) = transcript_id else {
            return;
        };
        let duration_ms = response.latency_ms.unwrap_or(0);
        let tokens = response.tokens_thinking.unwrap_or(0);
        self.mesh
            .require_transcripts()
            .map(|log| log.insert_thinking(transcript_id, &trace, duration_ms, tokens))
            .ok();
    }

    /// v1 `TranscriptService.set_deliberation_score`.
    pub fn set_deliberation_score(&mut self, score: f64) -> Result<(), TurnFailure> {
        let Some(id) = self.state.uid else {
            return Ok(());
        };
        self.mesh
            .require_transcripts()?
            .set_deliberation_score(id, score);
        Ok(())
    }

    /// v1 `_guard_runaway`: three identical texts in one turn is a loop, not an
    /// answer.
    pub fn guard_runaway_text(&mut self, text: &str) -> Result<(), TurnFailure> {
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

    /// v1 `PromptService.joined_line`'s consumer: a message that arrived while
    /// the turn was already running.
    pub fn append_joined_line(&mut self, row: &Transcript) -> Result<(), TurnFailure> {
        let line = self.mesh.require_prompts()?.joined_line(row);
        self.append(&line);
        Ok(())
    }

    /// v1 `_voice_presynthesis`'s row id: the settled answer, when there is one.
    pub fn settled_row(&self) -> Option<i64> {
        self.state.current_transcript_id
    }

    /// v1 `_link_files`: the upload rows this turn's message carries.
    pub fn link_files(&mut self, files: &[String]) {
        self.state.placed_attachments.extend(files.iter().cloned());
    }

    /// The params of a call as the loop hands them on: `None` reads as `{}`.
    pub fn params_or_empty(params: Option<&Value>) -> Value {
        params
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()))
    }
}
