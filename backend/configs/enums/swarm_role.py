from __future__ import annotations

from enum import StrEnum


class SwarmRole(StrEnum):
    """What one review agent of a swarm turn is asked to do."""

    REVIEWER      = "reviewer"
    RESULT_CRITIC = "result_critic"
    METHOD_CRITIC = "method_critic"
    VERIFIER      = "verifier"
