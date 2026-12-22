from __future__ import annotations

from typing import Literal

from .request import Request


class ThreadSendRequest(Request):
    thinking_level: Literal["none", "low", "medium", "high", "max", "swarm"] | None = None