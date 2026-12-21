from __future__ import annotations

from .response import Response


class ProfileDetailsResponse(Response):
    """The signed-in account's own profile as seen by its owner."""

    id: int
    username: str
    name: str | None
    gender: str | None
    dob: str | None
    avatar: str
    theme: str
    is_master: bool
    uploaded_avatars: list[str]


class ProfileAvatarResponse(Response):
    """The freshly stored avatar token after an upload."""

    avatar: str