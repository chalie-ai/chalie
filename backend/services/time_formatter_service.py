import logging
from datetime import datetime

from services.locale_service import format_date
from services.time_utils import utc_now, parse_utc

logger = logging.getLogger(__name__)


class TimeFormatterService:

    @staticmethod
    def duration(seconds: int | float) -> str:
        secs = max(0, int(seconds))
        if secs <= 60:
            return f"{secs}s"
        if secs < 3600:
            return f"{secs // 60}m"
        if secs < 86400:
            h = secs // 3600
            m = (secs % 3600) // 60
            return f"{h}h {m}m"
        d = secs // 86400
        h = (secs % 86400) // 3600
        return f"{d}d {h}h"

    @staticmethod
    def ago(past: datetime | str | int | float) -> str:
        if isinstance(past, (int, float)):
            secs = max(0.0, float(past))
        else:
            try:
                dt = parse_utc(past)
                delta = utc_now() - dt
                secs = max(0.0, delta.total_seconds())
            except Exception as e:
                logger.debug("[TimeFormatter] unparseable input %r → '0s ago': %s", past, e)
                secs = 0.0
        return f"{TimeFormatterService.duration(secs)} ago"

    @staticmethod
    def local(value: datetime | str | None, user_id: int, fmt: str = "%Y-%m-%d %H:%M") -> str | None:
        return format_date(value, user_id, fmt)
