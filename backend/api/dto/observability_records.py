from __future__ import annotations

from datetime import datetime

from .base import DTO


class RecordsPage(DTO):
    """One page of memory-index records, newest first. Rows stay raw dicts so
    each memory carries its keywords and its link pointers without a union."""

    generated_at: datetime
    rows: list[dict[str, object]]
    offset: int
    limit: int
    returned: int
    has_more: bool
