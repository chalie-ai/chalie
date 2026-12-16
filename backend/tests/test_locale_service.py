import sqlite3
from datetime import datetime, timezone

import pytest

from contracts.constants.auth import MASTER_USER_ID


def _seed_telemetry(db: sqlite3.Connection, **kwargs: object) -> None:
    from contracts.constants.auth import MASTER_USER_ID
    from services.telemetry_service import TelemetryService
    TelemetryService.write(MASTER_USER_ID, dict(kwargs))


@pytest.mark.unit
class TestLocaleServiceReads:
    def test_reads_stored_values(self, db: sqlite3.Connection) -> None:
        _seed_telemetry(db, timezone="Europe/Malta")
        from services.locale_service import get_timezone
        assert get_timezone(MASTER_USER_ID).key == "Europe/Malta"

    def test_defaults_when_empty(self, db: sqlite3.Connection) -> None:
        from services.locale_service import get_timezone
        assert get_timezone(MASTER_USER_ID).key == "UTC"

    def test_invalid_timezone_falls_back_to_utc(self, db: sqlite3.Connection) -> None:
        _seed_telemetry(db, timezone="Not/A/Zone")
        from services.locale_service import get_timezone
        assert get_timezone(MASTER_USER_ID).key == "UTC"


@pytest.mark.unit
class TestFormatDate:
    def test_for_ui_converts_to_user_timezone(self, db: sqlite3.Connection) -> None:
        _seed_telemetry(db, timezone="Europe/Malta")
        from services.locale_service import format_date
        dt = datetime(2026, 5, 17, 14, 0, tzinfo=timezone.utc)
        assert format_date(dt, "%H:%M", for_ui=True) == "16:00"

    def test_for_db_keeps_utc(self, db: sqlite3.Connection) -> None:
        _seed_telemetry(db, timezone="Europe/Malta")
        from services.locale_service import format_date
        dt = datetime(2026, 5, 17, 14, 0, tzinfo=timezone.utc)
        assert format_date(dt, "%H:%M", for_ui=False) == "14:00"

    def test_none_and_empty_return_none(self, db: sqlite3.Connection) -> None:
        from services.locale_service import format_date
        assert format_date(None, "%H:%M") is None
        assert format_date("", "%H:%M") is None
        assert format_date("not-a-date", "%H:%M") is None


@pytest.mark.unit
class TestCalculateInterval:
    def test_returns_utc_and_local(self, db: sqlite3.Connection) -> None:
        _seed_telemetry(db, timezone="Europe/Malta")
        from services.locale_service import calculate_interval
        dt = datetime(2026, 5, 17, 10, 0, tzinfo=timezone.utc)
        utc_dt, local_dt = calculate_interval(dt, "day", 1)
        assert utc_dt == datetime(2026, 5, 18, 10, 0, tzinfo=timezone.utc)
        assert local_dt.hour == 12

    def test_invalid_type_raises(self, db: sqlite3.Connection) -> None:
        from services.locale_service import calculate_interval
        with pytest.raises(ValueError):
            calculate_interval(datetime(2026, 1, 1, tzinfo=timezone.utc), "week", 1)
