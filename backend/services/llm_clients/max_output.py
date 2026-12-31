from __future__ import annotations

from typing import Callable

_REPORTED: dict[tuple[str, str], int | None] = {}


def reported_max_output(base_url: str, model: str, fetch: Callable[[], int | None]) -> int | None:
    key = (base_url, model)
    if _REPORTED.get(key) is None:
        _REPORTED[key] = fetch()
    return _REPORTED[key]
