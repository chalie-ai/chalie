from __future__ import annotations

from pydantic import Field

from .request import Request


class AccountRequest(Request):
    """Inbound body for account create/edit; ``username`` required, rest optional."""

    username: str = Field(..., min_length=1, max_length=200)
    name: str | None = Field(default=None, max_length=200)
    gender: str | None = None
    dob: str | None = None
    avatar: str | None = None


class AccountProviderGrant(Request):
    """Body for POST /api/accounts/providers/<id> — the provider ids the account may use."""

    provider_ids: list[int]