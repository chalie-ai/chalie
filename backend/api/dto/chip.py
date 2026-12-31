from __future__ import annotations

from .base import DTO


class DelegateRef(DTO):
    """The delegate thread a tool call spawned, addressed the way the threads read
    takes it: its full ``channel`` plus its ``thread_id``, with how it ended."""

    channel: str
    thread_id: int
    working: bool
    crashed: bool
    cancelled: bool


class Chip(DTO):
    """Per-row tool chip: the ability, its parsed ``params``, act-summary and lifecycle
    state, the ``delegate`` thread its call spawned, and what the goal critic replied."""

    id: int
    tool_name: str
    params: dict[str, object]
    summary: str
    state: str
    ended_at: str | None = None
    delegate: DelegateRef | None = None
    critic_reply: str | None = None
