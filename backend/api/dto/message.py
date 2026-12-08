from __future__ import annotations

from .attachment import Attachment
from .base import DTO
from .chip import Chip
from .segment import Segment


class Thinking(DTO):
    """One transcript row's thinking totals: how many traces it has, with their
    summed ``duration_ms`` and ``tokens``; the texts come from a read of the row."""

    count: int
    duration_ms: int
    tokens: int


class PlanTask(DTO):
    """One task of the plan the agent kept while working a message: its number,
    title, task and status."""

    number: int
    title: str
    task: str
    status: str


class ReplyFrom(DTO):
    """The subagent a late reply or a mid-run message came from, named by its
    tool, the summary of the call that started it, and the kind of arrival."""

    tool_name: str | None
    summary: str | None
    kind: str


class Message(DTO):
    """One transcript row of the conversation feed, with its role-conditional
    attachments, chips, segments, plan and thinking totals."""

    id: str
    role: str
    content: str
    timestamp: str
    created_at: str
    turn_id: int | None = None
    attachments: list[Attachment] | None = None
    tool_calls: list[Chip] | None = None
    segments: list[Segment] | None = None
    settled: bool | None = None
    joined: bool | None = None
    speaker: str | None = None
    reply_from: ReplyFrom | None = None
    voice_state: str | None = None
    thinking: Thinking | None = None
    plan: list[PlanTask] | None = None
