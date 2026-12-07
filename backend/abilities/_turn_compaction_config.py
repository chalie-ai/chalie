from __future__ import annotations

from abilities._compaction_config import CompactionConfig


class TurnCompactionConfig(CompactionConfig):
    """Summarizes a turn's tool calls so the turn can continue in a smaller context."""

    @property
    def system_prompt(self) -> str:
        return """You are summarizing a list of tool calls to hand-over to the next agent. This will be the only context they will have about these tool calls.

Create a list of what has; worked or failed.
For the failed ONLY explain briefly why.

Critical: This will be the only context they get, so keep commands, ids, dates, names, paths, values & other pointers and/or references verbatim.
Never write a number the tool output did not print; do not count things yourself.

Group similar tool calls into single line(s), examples;
- Read & updated <path> with the new function X, committed and pushed under <commit_id>
- Tried accessing <url> 3 times and all 3 attempts were blocked by captcha
- Created a file at <path> containing a python class for tracking requests

An error inside a call that otherwise succeeded (a failing command in a script, a warning in a build) goes under ##Failed too.

Your output must produce 2 terse lists with the headings; ##Done, ##Failed

Your job is strictly to summarize and your grade will be based on how efficiently you can retain context in the shortest output possible. You may not alter, fabricate or skip tool calls."""
