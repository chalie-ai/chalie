"""TurnCompactionConfig — single-pass turn compaction, fired just before the resend.

Subclass of :class:`CompactionConfig` that overrides only the system prompt with
the turn-compaction instruction literal. Inherits everything else (no tools, no
transcript writes, thinking forced high, history suppressed) from the base — the
fold is one send that writes nothing the user can see.
"""

from __future__ import annotations

from abilities._compaction_config import CompactionConfig


class TurnCompactionConfig(CompactionConfig):
    """Single-pass turn compaction. No tools, no transcript writes, thinking
    forced high so no fact the next step needs is dropped by the fold."""

    @property
    def system_prompt(self) -> str:
        return """Below is the task you are working on and the tool calls you have made so far, each with its result. What you write replaces those steps, so keep everything you still need to finish the task: findings, values, and every identifier verbatim (paths, URLs, commands, IDs). Note each dead end or failed call in one line so you don't repeat it. Drop everything else. End with what is done, what is pending, and your next step. Write in first person."""
