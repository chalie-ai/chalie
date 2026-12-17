from __future__ import annotations

from datetime import datetime

from .response import Response


class AccountResponse(Response):
    """Read shape for one account."""

    id: int
    username: str
    name: str | None
    gender: str | None
    dob: str | None
    avatar: str
    uploaded_avatars: list[str]
    active: bool
    is_master: bool
    provider_ids: list[int]
    created_at: datetime | None


class AccountCreated(AccountResponse):
    """Create-only shape carrying the one-time generated password (shown once)."""

    password: str


class AccountPassword(Response):
    """One-time regenerated account password."""

    password: str