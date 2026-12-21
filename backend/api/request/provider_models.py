from __future__ import annotations

from .request import Request


class ListModelsRequest(Request):
    """Inbound body for POST /api/providers/list-models; ``provider_id`` fills in a stored provider's host and key."""

    provider_id: int | None = None
    platform: str
    host: str | None = None
    api_key: str | None = None