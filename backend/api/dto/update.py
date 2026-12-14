from __future__ import annotations

from .base import DTO


class UpdateResult(DTO):
    """Whether the server-side ``chalie update`` was launched, plus why not when it wasn't."""

    updating: bool
    reason: str | None = None
