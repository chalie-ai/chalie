from __future__ import annotations

from .response import Response


class AgentPlanResponse(Response):
    done: int
    total: int


class AgentResponse(Response):
    """One ``agents`` row as plain data, plus the ``channel`` it runs on and the
    ``summary`` of the call that started it."""

    agent_id: int
    spawned_by_channel: str
    spawned_in_thread: int
    type: str
    prompt: str
    status: str
    response_id: int | None
    thread_id: int
    context_id: int | None
    channel: str
    summary: str
    plan: AgentPlanResponse | None = None
    model: str | None = None
