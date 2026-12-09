// v1: `backend/controllers/message_processor.py` at tip 3e356f5d — `_setup`
// 1036-1061 and what it runs before the first step (`_preemptive_compaction`
// 1062, `_read_thread_settings` 1077, `_run_thinking_gate` 1088,
// `_seed_turn_zero` 1106), plus `compact_idle` 442-467 and `_consume_joined`
// 798-809. The lane bookkeeping of `deliver`/`_drain_lane` (294-441) enters as
// `queue_waiting`; `_open_input_row` 520 lives in writer.rs, and `place_uploads`
// 1117 is the files pass (`mesh.rs`'s `Files` port). Wave 2 of
// plan/turn-loop-waves.md.
//
// The order is v1's order, and it is load-bearing: the thread's stored settings
// have to be read before the thinking gate can answer, and the preemptive
// compaction has to run before the first send, not after it.

use super::turn::{PREEMPTIVE_COMPACTION_AT, Turn};
use super::turn_error::TurnFailure;

impl Turn {
    /// v1 `_setup`: everything that must be true before step one.
    pub fn setup(&mut self) -> Result<(), TurnFailure> {
        if self.state.turn_id == -1 {
            self.state.turn_id = self
                .mesh
                .require_transcripts()?
                .allocate_turn(None, &self.state.channel);
        }
        if let Some(kind) = self.state.config.type_value() {
            self.state.execution = self
                .mesh
                .require_ledger()?
                .open_for_role(&self.state.channel, kind);
        }
        self.state.agent = self.mesh.require_agents()?.of_channel(&self.state.channel);
        self.read_thread_settings()?;
        self.preemptive_compaction()?;
        self.seed_turn_zero()?;
        self.open_input_row(false)?;
        self.state.active_tools = self.state.config.always_available.clone();
        self.run_thinking_gate();
        Ok(())
    }

    /// v1 `_read_thread_settings`: the provider and the thinking level stored on
    /// the thread row outrank the config's own defaults; a thread with no row of
    /// its own takes the provider the caller named in its metadata.
    pub fn read_thread_settings(&mut self) -> Result<(), TurnFailure> {
        let threads = self.mesh.require_threads()?;
        let Some(thread) = threads.of(&self.state.channel, self.state.turn_id) else {
            self.state.provider_id = self.state.metadata.provider_id();
            return Ok(());
        };
        // v1 resolves the provider first — `metadata.get("provider_id",
        // thread.provider_id)` — and only then compares the answer with what the
        // row stores, so the write carries the resolved id and not a config
        // default that may still be `None`.
        let resolved = self.state.metadata.provider_id().or(thread.provider_id);
        self.state.provider_id = self.mesh.require_model()?.chat_provider(resolved);
        let stored = thread.provider_id.unwrap_or(0);
        if let Some(chosen) = resolved
            && chosen != stored
        {
            threads.set_settings(
                &self.state.channel,
                self.state.turn_id,
                resolved,
                &thread.thinking_level,
            );
        }
        self.state.thinking_override = matches!(thread.thinking_level.as_str(), "medium" | "high")
            .then(|| thread.thinking_level.clone());
        Ok(())
    }

    /// v1 `_preemptive_compaction`: a thread that opens at 85% of its window is
    /// compacted before the first send, so the turn never starts by failing.
    pub fn preemptive_compaction(&mut self) -> Result<(), TurnFailure> {
        if self.state.config.suppress_history {
            return Ok(());
        }
        let threads = self.mesh.require_threads()?;
        // v1 reads `thread.context_size`; v2's `models::thread::Thread` has no
        // such column yet, so the ratio arrives through the port (residue,
        // plan/turn-loop-waves.md).
        let Some(size) = threads.context_size(&self.state.channel, self.state.turn_id) else {
            return Ok(());
        };
        self.state.previous_context_size = size;
        if size <= PREEMPTIVE_COMPACTION_AT {
            return Ok(());
        }
        // v1 logs the ratio it is compacting at; v2 has no logging facade yet.
        self.compact_thread()
    }

    /// v1 `_seed_turn_zero`: a memory-seeded thread gets its turn-0 rows before
    /// anything else, so the model's first read finds them.
    pub fn seed_turn_zero(&mut self) -> Result<(), TurnFailure> {
        if !self.state.config.memory_seed || self.state.config.skip_transcript {
            return Ok(());
        }
        if self.turn_exists()? {
            return Ok(());
        }
        self.state.seeding_turn_zero = true;
        self.state.turn_id = 0;
        self.open_input_row(false)?;
        self.state.turn_id = if self.state.turn_id == 0 {
            self.mesh
                .require_transcripts()?
                .allocate_turn(None, &self.state.channel)
        } else {
            self.state.turn_id
        };
        self.state.seeding_turn_zero = false;
        Ok(())
    }

    /// v1 `_run_thinking_gate`: the per-turn override the gate returns outranks
    /// the thread's stored level. The gate itself is the provider pass; without
    /// it the stored level stands, which is v1's no-gate path.
    pub fn run_thinking_gate(&mut self) {
        let Some(gate) = self.mesh.thinking_gate() else {
            return;
        };
        let score = gate.classify(&self.state.raw_input);
        self.state.thinking_override = score.map(|score| gate.bucket(score));
    }

    /// v1 `_consume_joined`: the rows that arrived while the turn ran, filed
    /// under the anchor row and put in front of the model as user lines.
    pub fn consume_joined(&mut self) -> Result<(), TurnFailure> {
        let rows = self.mesh.require_transcripts()?.joined_since(
            &self.state.channel,
            self.state.turn_id,
            self.state.consumed_through,
        );
        if rows.is_empty() {
            return Ok(());
        }
        let Some(anchor) = self.state.current_transcript_id else {
            return Err(TurnFailure::other(format!(
                "turn {}: joined messages arrived with no row to file them under",
                self.state.turn_id
            )));
        };
        self.state
            .consumed_joins
            .entry(anchor)
            .or_default()
            .extend(rows.iter().cloned());
        if let Some(last) = rows.last() {
            self.state.consumed_through = last.id;
        }
        for row in &rows {
            self.append_joined_line(row)?;
        }
        Ok(())
    }
}

/// v1's `_open_input_row` runs through `_setup`; the joined variant is the
/// nudge row in writer.rs. The two are the same port call with `joined` flipped.
impl Turn {
    /// v1 `MessageProcessor.compact_idle`: an idle thread is compacted by the
    /// scheduler, not by the loop, and this is the entry point the scheduler
    /// calls. The scheduler is a later pass.
    pub fn idle_since_nudge(&self) -> bool {
        self.state.idle_since_nudge
    }

    /// v1 `_blocks_waiting`' queue half, kept with the queue port.
    pub fn queue_waiting(&self) -> Result<bool, TurnFailure> {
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
}
