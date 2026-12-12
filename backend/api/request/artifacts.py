from __future__ import annotations

from typing import Literal

from .request import Request


class ArtifactRequest(Request):
    """Inbound body for an artifact visibility change."""

    visibility: Literal["private", "public"]
