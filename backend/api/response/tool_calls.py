from __future__ import annotations

from api.dto.base import DTO
from api.dto.chip import DelegateRef

from .response import Response


class Page(DTO):
    """One page a browsing call reached: its url and title."""

    url: str
    title: str


class ToolCallDetail(Response):
    """One tool call's full record, with its card's data when its result renders as a card."""

    id: int
    tool_name: str
    params: dict[str, object]
    result: str | None
    summary: str
    state: str
    created_at: str
    ended_at: str | None = None
    delegate: DelegateRef | None = None
    pages: list[Page]
    card: object | None = None
    critic_reply: str | None = None
