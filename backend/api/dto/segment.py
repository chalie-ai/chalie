from __future__ import annotations

from .base import DTO


class Segment(DTO):
    """One span of a parsed message: plain text, or a tool card naming the call it renders."""

    type: str
    content: str | None = None
    tag: str | None = None
    synthesis: str | None = None
    tool_call_id: int | None = None
    created_at: str | None = None
