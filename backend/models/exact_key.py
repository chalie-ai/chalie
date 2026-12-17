from __future__ import annotations

from typing import ClassVar, Self

from models.data_graph import DataGraphRow
from services.time_utils import utc_now


class ExactKeyRow(DataGraphRow):
    """Exact-key upsert with temporal supersession. Abstract: subclasses set
    :attr:`KIND`; every read/write below scopes to it and the account."""

    _SUPERSEDE_RW_FACTOR: ClassVar[float] = 0.5

    @classmethod
    def active_by_key(cls, user_id: int, key: str) -> Self | None:
        return (cls.filter("user_id", user_id).filter("kind", cls.KIND)
                   .filter("key", key).filter("active", 1).first())

    @classmethod
    def store(cls, user_id: int, key: str, value: str, source: str | None = None) -> tuple[Self, str, str | None]:
        now = utc_now().isoformat()
        existing = cls.active_by_key(user_id, key)
        if existing is None:
            row = cls(user_id=user_id, kind=cls.KIND, key=key, value=value, source=source,
                      first_seen_at=now, last_confirmed_at=now).save()
            return row, "created", None
        old_value = existing.value
        if (value or "").lower().strip() == (existing.value or "").lower().strip():
            return existing.reinforce(), "reinforced", old_value
        existing.demote()
        row = cls(user_id=user_id, kind=cls.KIND, key=key, value=value, source=source,
                  first_seen_at=now, last_confirmed_at=now, valid_from=now).save()
        return row, "superseded", old_value

    def demote(self) -> Self:
        self.active = 0
        self.retrieval_weight *= self._SUPERSEDE_RW_FACTOR
        self.valid_to = utc_now().isoformat()
        return self.save()

