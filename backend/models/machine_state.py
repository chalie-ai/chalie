from __future__ import annotations

from typing import ClassVar, Self

from contracts.search_config import SearchConfig
from models.exact_key import ExactKeyRow


class MachineStateRow(ExactKeyRow):
    KIND: ClassVar[str] = "machine_state"

    __search__: ClassVar[SearchConfig | None] = None

    @classmethod
    def newest_active_by_key(cls, user_id: int, key: str) -> Self | None:
        return cls.live(user_id).filter("key", key).order_by("id DESC").first()
