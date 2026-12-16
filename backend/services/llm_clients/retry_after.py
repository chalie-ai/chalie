# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import math
import re
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime

_RETRY_DELAY_RE = re.compile(r"^(\d+(?:\.\d+)?)s$")


def retry_after_seconds(headers: object, body: object) -> float | None:
    for value in (
        _header_seconds(headers, "retry-after-ms", millis=True),
        _header_seconds(headers, "Retry-After", millis=False),
        _body_seconds(body),
    ):
        if value is not None:
            return value
    return None


def retry_after_from_exc(exc: BaseException) -> float | None:
    response = getattr(exc, 'response', None)
    headers = getattr(response, 'headers', None)
    body = getattr(exc, 'body', None)
    value = retry_after_seconds(headers, body)
    if value is not None:
        return value
    details = getattr(exc, 'details', None)
    value = retry_after_seconds(None, details)
    if value is not None:
        return value
    return retry_after_seconds(None, _response_json(response))


def _response_json(response: object) -> object:
    json_fn = getattr(response, 'json', None)
    if not callable(json_fn):
        return None
    try:
        return json_fn()
    except Exception:
        return None


def _header_seconds(headers: object, name: str, *, millis: bool) -> float | None:
    get = getattr(headers, "get", None)
    if not callable(get):
        return None
    try:
        raw = get(name)
    except Exception:  # noqa: BLE001
        return None
    if raw is None:
        return None
    text = str(raw).strip()
    if millis:
        seconds = _finite_seconds(text)
        if seconds is None:
            return None
        return seconds / 1000.0
    seconds = _finite_seconds(text)
    if seconds is not None:
        return seconds
    try:
        when = parsedate_to_datetime(text)
    except (TypeError, ValueError):
        return None
    if when.tzinfo is None:
        return None
    return max((when - datetime.now(timezone.utc)).total_seconds(), 0.0)


def _body_seconds(body: object) -> float | None:
    if not isinstance(body, dict):
        return None
    for container in (body, body.get("error")):
        if isinstance(container, dict):
            value = _plain_seconds(container.get("retry_after"))
            if value is not None:
                return value
    error = body.get("error")
    if isinstance(error, dict):
        value = _retry_info_seconds(error.get("details"))
        if value is not None:
            return value
    return None


def _plain_seconds(value: object) -> float | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        return _finite_seconds(value)
    if isinstance(value, str):
        return _finite_seconds(value.strip())
    return None


def _finite_seconds(value: object) -> float | None:
    if isinstance(value, bool) or not isinstance(value, (int, float, str)):
        return None
    try:
        seconds = float(value)
    except (TypeError, ValueError, OverflowError):
        return None
    if not math.isfinite(seconds):
        return None
    return max(seconds, 0.0)


def _retry_info_seconds(details: object) -> float | None:
    if not isinstance(details, list):
        return None
    for entry in details:
        if not isinstance(entry, dict):
            continue
        type_name = entry.get("@type")
        if not isinstance(type_name, str) or not type_name.endswith("google.rpc.RetryInfo"):
            continue
        delay = entry.get("retryDelay")
        if not isinstance(delay, str):
            continue
        match = _RETRY_DELAY_RE.match(delay.strip())
        if match is None:
            continue
        return _finite_seconds(match.group(1))
    return None
