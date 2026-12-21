from __future__ import annotations

from typing import Literal

from pydantic import Field

from .request import Request


class ProfileDetailsRequest(Request):
    """Self-service profile edit; omitted fields keep their current value."""

    username: str | None = Field(default=None, max_length=200)
    name: str | None = Field(default=None, max_length=200)
    gender: str | None = None
    dob: str | None = None
    avatar: str | None = None
    theme: Literal["system", "light", "dark"] | None = None


class ProfilePasswordRequest(Request):
    """Body for POST /api/profile/password — verify-then-rotate credentials."""

    current_password: str = Field(..., max_length=1000)
    new_password: str = Field(..., max_length=1000)