from __future__ import annotations

from datetime import datetime

from .response import Response


class PolicyResponse(Response):
    """Read shape for one policy triple, enriched for the Brain UI."""

    channel: str
    permission: str
    setting: str
    label: str
    group: str | None = None


class BlockedEntryResponse(Response):
    """Read shape for one blocked-action log entry."""

    action_id: str
    context: str
    reason: str
    created_at: datetime


class PermissionOriginResponse(Response):
    """Where an open ask or a browsing run's tab belongs — the thread it shows on."""

    type: str
    thread_id: int
