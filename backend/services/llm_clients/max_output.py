from __future__ import annotations

import logging
from typing import Callable

logger = logging.getLogger(__name__)

_REPORTED: dict[tuple[str, str], int | None] = {}


def reported_max_output(base_url: str, model: str, fetch: Callable[[], int | None]) -> int | None:
    key = (base_url, model)
    if _REPORTED.get(key) is None:
        try:
            _REPORTED[key] = fetch()
        except Exception as exc:
            logger.warning("Maximum output of model=%s at %s is unavailable: %s", model, base_url, exc)
    return _REPORTED.get(key)
