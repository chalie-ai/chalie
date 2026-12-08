from __future__ import annotations

from .response import Response


class ThinkingTraces(Response):
    """One transcript row's stored chain-of-thought trace texts, in row order."""

    transcript_id: int
    traces: list[str]
