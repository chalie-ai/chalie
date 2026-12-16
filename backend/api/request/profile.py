from __future__ import annotations

from pydantic import Field

from .request import Request


class ProfileDetailsRequest(Request):
    """Self-service profile edit; omitted fields keep their current value."""

    name: str | None = Field(default=None, max_length=200)
    gender: str | None = None
    dob: str | None = None
    avatar: str | None = None


class ProfileUsernameRequest(Request):
    """Body for POST /api/profile/username — the new handle."""

    username: str = Field(..., min_length=1, max_length=200)


class ProfilePasswordRequest(Request):
    """Body for POST /api/profile/password — verify-then-rotate credentials."""

    current_password: str = Field(..., max_length=1000)
    new_password: str = Field(..., max_length=1000)