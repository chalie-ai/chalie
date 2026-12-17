from __future__ import annotations

import functools
from datetime import datetime

from services.locale_service import get_timezone


@functools.lru_cache(maxsize=256)
def parse_field(expr: str, lo: int, hi: int) -> frozenset[int]:
    if not expr or not expr.strip():
        raise ValueError("Empty cron field expression.")

    values: set[int] = set()
    for token in expr.split(","):
        token = token.strip()
        if not token:
            raise ValueError(f"Empty token in cron expression {expr!r}.")
        values |= _parse_token(token, lo, hi)
    return frozenset(values)


def _parse_token(token: str, lo: int, hi: int) -> set[int]:
    step = None
    if "/" in token:
        token, s = token.split("/", 1)
        try:
            step = int(s)
        except ValueError:
            raise ValueError(f"Invalid step in token {token!r}.")
        if step <= 0:
            raise ValueError(f"Step must be >= 1, got {step}.")

    if token == "*":
        if step is not None:
            return set(range(lo, hi + 1, step))
        return set(range(lo, hi + 1))

    if "-" in token:
        parts = token.split("-", 1)
        try:
            start = int(parts[0])
            end = int(parts[1])
        except ValueError:
            raise ValueError(f"Invalid range in token {token!r}.")
        if start > end:
            raise ValueError(
                f"Range start {start} is greater than end {end} in token {token!r}."
            )
        if start < lo or end > hi:
            raise ValueError(
                f"Range {start}-{end} is outside allowed bounds [{lo}, {hi}] "
                f"in token {token!r}."
            )
        if step is not None:
            return set(range(start, end + 1, step))
        return set(range(start, end + 1))

    try:
        n = int(token)
    except ValueError:
        raise ValueError(f"Invalid cron token {token!r}.")
    if n < lo or n > hi:
        raise ValueError(
            f"Value {n} is outside allowed bounds [{lo}, {hi}] in token {token!r}."
        )
    if step is not None:
        return set(range(n, hi + 1, step))
    return {n}


def validate_cron(
    minute: str, hour: str, dom: str, month: str, dow: str
) -> None:
    _validate_one("minute", minute, 0, 59)
    _validate_one("hour", hour, 0, 23)
    _validate_one("dom", dom, 1, 31)
    _validate_one("month", month, 1, 12)
    _validate_one("dow", dow, 0, 7)


def _validate_one(name: str, expr: str, lo: int, hi: int) -> None:
    try:
        parse_field(expr, lo, hi)
    except ValueError as exc:
        raise ValueError(f"{name}: {exc}") from None


def matches(
    now_utc: datetime,
    minute: str,
    hour: str,
    dom: str,
    month: str,
    dow: str,
    user_id: int,
) -> bool:
    local = now_utc.astimezone(get_timezone(user_id))

    minset = parse_field(minute, 0, 59)
    hourset = parse_field(hour, 0, 23)
    domset = parse_field(dom, 1, 31)
    monthset = parse_field(month, 1, 12)
    dowset = parse_field(dow, 0, 7)
    if 7 in dowset:
        dowset = frozenset((dowset - {7}) | {0})

    dow_now = (local.weekday() + 1) % 7

    dom_star = dom.strip() == "*"
    dow_star = dow.strip() == "*"
    if dom_star and dow_star:
        day_ok = True
    elif dom_star != dow_star:
        day_ok = (dow_now in dowset) if dom_star else (local.day in domset)
    else:
        day_ok = (local.day in domset) or (dow_now in dowset)

    return (
        (local.minute in minset)
        and (local.hour in hourset)
        and (local.month in monthset)
        and day_ok
    )
