from __future__ import annotations

from typing import ClassVar, Self

from models.data_graph import DataGraphRow
from services.time_utils import utc_now


class ContactRow(DataGraphRow):
    KIND: ClassVar[str] = "contact"

    @classmethod
    def active_by_key(cls, user_id: int, key: str) -> Self | None:
        return (cls.filter("user_id", user_id).filter("kind", cls.KIND)
                   .filter("key", key).filter("active", 1).first())

    @classmethod
    def store(cls, user_id: int, key: str, value: str, source: str | None = None) -> Self:
        now = utc_now().isoformat()
        existing = cls.active_by_key(user_id, key)
        if existing is None:
            return cls(
                user_id=user_id, kind=cls.KIND, key=key, value=value, source=source,
                first_seen_at=now, last_confirmed_at=now,
            ).save()
        if (value or "").lower().strip() == (existing.value or "").lower().strip():
            return existing.reinforce()
        return cls(
            user_id=user_id, kind=cls.KIND, key=key, value=value, source=source,
            first_seen_at=now, last_confirmed_at=now,
        ).save()
