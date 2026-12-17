import logging
from datetime import datetime, timezone
from typing import cast
from zoneinfo import ZoneInfo

from contracts.constants.auth import MASTER_USER_ID
from services.time_utils import utc_now, parse_utc

logger = logging.getLogger(__name__)

def read_locale_fields(user_id: int) -> dict[str, object]:
    try:
        from services.telemetry_service import TelemetryService
        telemetry = TelemetryService.read(user_id)
        location = telemetry.location or {}
        fields: dict[str, object] = {
            "timezone": telemetry.timezone,
            "locale": telemetry.locale,
            "language": telemetry.language,
            "currency": telemetry.currency,
            "location.lat": location.get("lat"),
            "location.lon": location.get("lon"),
            "location_name": telemetry.location_name,
        }
        return {key: value for key, value in fields.items() if value is not None}
    except Exception:
        return {}


def get_timezone(user_id: int) -> ZoneInfo:
    fields = read_locale_fields(user_id)
    tz_name = fields.get("timezone")
    if tz_name:
        try:
            return ZoneInfo(cast(str, tz_name))
        except Exception:
            logger.debug("[LOCALE] Invalid timezone '%s', falling back to UTC", tz_name)
    return ZoneInfo("UTC")


def get_timezone_name(user_id: int) -> str:
    fields = read_locale_fields(user_id)
    return cast(str, fields.get("timezone")) or "UTC"


CHAT_TIMESTAMP_FMT = "%d %b %H:%M"


def format_date(dt: datetime | str | None, fmt: str = "%Y-%m-%d %H:%M", for_ui: bool = False) -> str | None:
    if dt is None:
        return None
    if isinstance(dt, str):
        if not dt.strip():
            return None
        dt = parse_utc(dt)
    elif isinstance(dt, datetime):
        dt = parse_utc(dt)
    else:
        return None

    if dt.year <= 1:
        return None

    if for_ui:
        dt = dt.astimezone(get_timezone(MASTER_USER_ID))
    else:
        dt = dt.astimezone(timezone.utc)

    return dt.strftime(fmt)


def to_local(dt: datetime | str) -> datetime:
    parsed = parse_utc(dt)
    return parsed.astimezone(get_timezone(MASTER_USER_ID))


def local_now() -> datetime:
    return utc_now().astimezone(get_timezone(MASTER_USER_ID))


def parse_local(dt: datetime | str) -> datetime:
    if isinstance(dt, str):
        dt = datetime.fromisoformat(dt.strip())
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=get_timezone(MASTER_USER_ID))
    return dt.astimezone(timezone.utc)


def calculate_interval(
    date_time: datetime | str,
    interval_type: str,
    interval: int,
) -> tuple[datetime, datetime]:
    from datetime import timedelta

    base = parse_utc(date_time)

    deltas = {
        "day": timedelta(days=interval),
        "hour": timedelta(hours=interval),
        "minute": timedelta(minutes=interval),
    }
    delta = deltas.get(interval_type)
    if delta is None:
        raise ValueError(f"Unknown interval_type: {interval_type!r}. Use 'day', 'hour', or 'minute'.")

    next_utc = base + delta
    next_local = next_utc.astimezone(get_timezone(MASTER_USER_ID))
    return next_utc, next_local
