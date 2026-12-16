# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

import sqlite3
from datetime import datetime, timezone
from zoneinfo import ZoneInfo

import pytest

from contracts.constants.auth import MASTER_USER_ID
from services.cron_schedule import matches, parse_field, validate_cron

pytestmark = pytest.mark.unit

_TZ = "Europe/Malta"
_MT = ZoneInfo(_TZ)


def _seed_timezone(db: sqlite3.Connection, tz_name: str = _TZ) -> None:
    from contracts.constants.auth import MASTER_USER_ID
    from services.telemetry_service import TelemetryService

    TelemetryService.write(MASTER_USER_ID, {"timezone": tz_name})


def _utc(y: int, mo: int, d: int, h: int, mi: int) -> datetime:
    return datetime(y, mo, d, h, mi, tzinfo=timezone.utc)


def test_parse_field_star_is_full_range() -> None:
    assert parse_field("*", 0, 59) == frozenset(range(0, 60))
    assert parse_field("*", 1, 12) == frozenset(range(1, 13))


def test_parse_field_step_every_5() -> None:
    assert parse_field("*/5", 0, 59) == frozenset(range(0, 60, 5))


def test_parse_field_comma_list() -> None:
    assert parse_field("0,15,30,45", 0, 59) == frozenset({0, 15, 30, 45})


def test_parse_field_inclusive_range() -> None:
    assert parse_field("9-17", 0, 23) == frozenset(range(9, 18))


def test_parse_field_range_with_step() -> None:
    assert parse_field("0-30/10", 0, 59) == frozenset({0, 10, 20, 30})


def test_parse_field_single_value() -> None:
    assert parse_field("7", 0, 23) == frozenset({7})


def test_parse_field_union_of_shapes() -> None:
    assert parse_field("0,10-12,*/20", 0, 59) == frozenset({0, 10, 11, 12, 20, 40})


@pytest.mark.parametrize("expr", ["", "  ", "*/0", "*/-1", "60", "8-3", "mon", "5-", "1,,2", "1-2-3"])
def test_parse_field_rejects_malformed(expr: str) -> None:
    with pytest.raises(ValueError):
        parse_field(expr, 0, 59)


def test_validate_cron_accepts_any_combination() -> None:
    validate_cron("*/5", "*", "*", "*", "*")
    validate_cron("0", "9", "*", "*", "1-5")
    validate_cron("30", "*", "1,15", "*", "*")
    validate_cron("0", "0", "1", "1", "0")


@pytest.mark.parametrize(
    ("field", "args", "prefix"),
    [
        ("minute", ("60", "*", "*", "*", "*"), "minute:"),
        ("minute", ("", "*", "*", "*", "*"), "minute:"),
        ("hour", ("*", "24", "*", "*", "*"), "hour:"),
        ("dom", ("*", "*", "0", "*", "*"), "dom:"),
        ("dom", ("*", "*", "8-3", "*", "*"), "dom:"),
        ("month", ("*", "*", "*", "13", "*"), "month:"),
        ("dow", ("*", "*", "*", "*", "8"), "dow:"),
        ("dow", ("*", "*", "*", "*", "mon"), "dow:"),
    ],
)
def test_validate_cron_rejects_with_field_prefix(
    field: str, args: tuple[str, str, str, str, str], prefix: str
) -> None:
    with pytest.raises(ValueError) as exc:
        validate_cron(*args)
    assert str(exc.value).startswith(prefix), f"{field} error must name its field"


def test_all_star_matches_every_instant(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    now_utc = _utc(2026, 4, 1, 13, 47)
    assert matches(now_utc, "*", "*", "*", "*", "*", user_id=MASTER_USER_ID) is True


def test_exact_local_time_matches(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    now_utc = _utc(2026, 6, 15, 10, 30)
    local = now_utc.astimezone(_MT)
    assert matches(
        now_utc,
        str(local.minute),
        str(local.hour),
        str(local.day),
        str(local.month),
        "*",
        user_id=MASTER_USER_ID,
    ) is True


def test_wrong_minute_fails(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    now_utc = _utc(2026, 6, 15, 10, 30)
    local = now_utc.astimezone(_MT)
    wrong_minute = (local.minute + 1) % 60
    assert matches(now_utc, str(wrong_minute), str(local.hour), "*", "*", "*", user_id=MASTER_USER_ID) is False


def test_wrong_hour_fails(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    now_utc = _utc(2026, 6, 15, 10, 30)
    local = now_utc.astimezone(_MT)
    wrong_hour = (local.hour + 1) % 24
    assert matches(now_utc, str(local.minute), str(wrong_hour), "*", "*", "*", user_id=MASTER_USER_ID) is False


def test_every_5_minutes(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    assert matches(_utc(2026, 6, 15, 10, 30), "*/5", "*", "*", "*", "*", user_id=MASTER_USER_ID) is True
    assert matches(_utc(2026, 6, 15, 10, 32), "*/5", "*", "*", "*", "*", user_id=MASTER_USER_ID) is False


def test_minute_comma_list(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    assert matches(_utc(2026, 6, 15, 10, 30), "0,15,30,45", "*", "*", "*", "*", user_id=MASTER_USER_ID) is True
    assert matches(_utc(2026, 6, 15, 10, 32), "0,15,30,45", "*", "*", "*", "*", user_id=MASTER_USER_ID) is False


def test_hour_range(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    now_utc = _utc(2026, 6, 15, 10, 30)
    assert matches(now_utc, "*", "9-17", "*", "*", "*", user_id=MASTER_USER_ID) is True
    assert matches(now_utc, "*", "0-6", "*", "*", "*", user_id=MASTER_USER_ID) is False


def test_weekday_range_matches_only_on_weekdays(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    monday = _utc(2026, 6, 15, 10, 30)
    saturday = _utc(2026, 6, 13, 10, 30)
    sunday = _utc(2026, 6, 14, 10, 30)
    assert matches(monday, "*", "*", "*", "*", "1-5", user_id=MASTER_USER_ID) is True
    assert matches(saturday, "*", "*", "*", "*", "1-5", user_id=MASTER_USER_ID) is False
    assert matches(sunday, "*", "*", "*", "*", "1-5", user_id=MASTER_USER_ID) is False


def test_sunday_matches_both_0_and_7(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    sunday = _utc(2026, 6, 14, 10, 30)
    assert matches(sunday, "*", "*", "*", "*", "0", user_id=MASTER_USER_ID) is True
    assert matches(sunday, "*", "*", "*", "*", "7", user_id=MASTER_USER_ID) is True
    monday = _utc(2026, 6, 15, 10, 30)
    assert matches(monday, "*", "*", "*", "*", "0", user_id=MASTER_USER_ID) is False
    assert matches(monday, "*", "*", "*", "*", "7", user_id=MASTER_USER_ID) is False


def test_dom_and_dow_both_restricted_is_an_or(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    friday_the_13th = _utc(2026, 11, 13, 10, 30)
    dom13_not_friday = _utc(2026, 6, 13, 10, 30)
    friday_not_13th = _utc(2026, 6, 19, 10, 30)
    neither = _utc(2026, 6, 15, 10, 30)

    assert matches(friday_the_13th, "*", "*", "13", "*", "5", user_id=MASTER_USER_ID) is True
    assert matches(dom13_not_friday, "*", "*", "13", "*", "5", user_id=MASTER_USER_ID) is True
    assert matches(friday_not_13th, "*", "*", "13", "*", "5", user_id=MASTER_USER_ID) is True
    assert matches(neither, "*", "*", "13", "*", "5", user_id=MASTER_USER_ID) is False


def test_only_dom_restricted_governs_alone(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    now_utc = _utc(2026, 6, 15, 10, 30)
    assert matches(now_utc, "*", "*", "15", "*", "*", user_id=MASTER_USER_ID) is True
    assert matches(now_utc, "*", "*", "16", "*", "*", user_id=MASTER_USER_ID) is False


def test_dom_31_never_fires_in_february(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    feb_instant = _utc(2026, 2, 15, 10, 30)
    assert matches(feb_instant, "*", "*", "31", "*", "*", user_id=MASTER_USER_ID) is False


def test_month_field_restricts(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    june = _utc(2026, 6, 15, 10, 30)
    assert matches(june, "*", "*", "*", "6", "*", user_id=MASTER_USER_ID) is True
    assert matches(june, "*", "*", "*", "7", "*", user_id=MASTER_USER_ID) is False
    assert matches(june, "*", "*", "*", "*/3", "*", user_id=MASTER_USER_ID) is False


def test_local_day_boundary_crossing(db: sqlite3.Connection) -> None:
    _seed_timezone(db)
    now_utc = _utc(2026, 6, 15, 23, 30)
    local = now_utc.astimezone(_MT)
    assert local.day != now_utc.day, "fixture must actually cross a day boundary"

    assert matches(
        now_utc, str(local.minute), str(local.hour), str(now_utc.day), "*", "*",
        user_id=MASTER_USER_ID,
    ) is False
    assert matches(
        now_utc, str(local.minute), str(local.hour), str(local.day), "*", "*",
        user_id=MASTER_USER_ID,
    ) is True
