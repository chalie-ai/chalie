from __future__ import annotations

from .base import DTO


class SystemStatus(DTO):
    """System health: aggregate status + memory/storage sub-dicts + optional degradation errors."""

    status: str
    memory: dict[str, object]
    storage: dict[str, object]
    memory_store_error: str | None = None
    database_error: str | None = None
