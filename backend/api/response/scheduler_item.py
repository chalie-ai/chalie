from __future__ import annotations

from datetime import datetime
from typing import cast

from models.scheduled_item import ScheduledItem
from services.locale_service import format_date
from .response import Response

_LOCAL_ISO_FMT = "%Y-%m-%dT%H:%M:%S%z"


class SchedulerItem(Response):
    """Read shape for one scheduled item — the full list row."""

    id: int
    message: str
    start_at: str | None
    minute: str
    hour: str
    day: str
    month: str
    weekday: str
    enabled: int
    channel: str | None
    created_by_session: str | None
    created_at: datetime

    @classmethod
    def from_model(cls, item: ScheduledItem) -> "SchedulerItem":
        return cls(
            id=cast(int, item.id),
            message=item.message,
            start_at=format_date(item.start_at, item.user_id, fmt=_LOCAL_ISO_FMT),
            minute=item.cron_minute,
            hour=item.cron_hour,
            day=item.cron_dom,
            month=item.cron_month,
            weekday=item.cron_dow,
            enabled=item.enabled,
            channel=item.channel,
            created_by_session=item.created_by_session,
            created_at=cast(datetime, item.created_at),
        )
