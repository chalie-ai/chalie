import logging
from datetime import datetime, timezone
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from models.user import User
from services.time_utils import utc_now, parse_utc

logger = logging.getLogger(__name__)

_warned_no_timezone: set[int] = set()

def read_locale_fields(user_id: int) -> dict[str, object]:
    try:
        from services.telemetry_service import TelemetryService
        telemetry = TelemetryService.read(user_id)
        location = telemetry.location or {}
        fields: dict[str, object] = {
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


def stored_timezone(user_id: int) -> str | None:
    user = User.get(user_id)
    return user.timezone if user is not None and user.timezone else None


def get_timezone_name(user_id: int) -> str:
    name = stored_timezone(user_id)
    if name is None:
        if user_id not in _warned_no_timezone:
            _warned_no_timezone.add(user_id)
            logger.warning(f"[LOCALE] Account {user_id} has no time zone saved; using UTC")
        return "UTC"
    return name


def get_timezone(user_id: int) -> ZoneInfo:
    return ZoneInfo(get_timezone_name(user_id))


def is_timezone_name(name: object) -> bool:
    if not isinstance(name, str):
        return False
    try:
        ZoneInfo(name)
    except (ZoneInfoNotFoundError, ValueError, OSError):
        return False
    return True


def save_timezone(user_id: int, name: object) -> None:
    if not is_timezone_name(name):
        logger.warning(f"[LOCALE] Ignoring invalid time zone {name!r} for account {user_id}")
        return
    if stored_timezone(user_id) != name:
        User.update(user_id, timezone=name)


CHAT_TIMESTAMP_FMT = "%d %b %H:%M"
LOCAL_ISO_FMT = "%Y-%m-%dT%H:%M:%S"


def format_date(dt: datetime | str | None, user_id: int, fmt: str = "%Y-%m-%d %H:%M") -> str | None:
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

    dt = dt.astimezone(get_timezone(user_id))

    return dt.strftime(fmt)


def to_local(dt: datetime | str, user_id: int) -> datetime:
    parsed = parse_utc(dt)
    return parsed.astimezone(get_timezone(user_id))


def local_now(user_id: int) -> datetime:
    return utc_now().astimezone(get_timezone(user_id))


def parse_local(dt: datetime | str, user_id: int) -> datetime:
    if isinstance(dt, str):
        dt = datetime.fromisoformat(dt.strip())
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=get_timezone(user_id))
    return dt.astimezone(timezone.utc)
