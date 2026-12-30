import threading
import time
from collections.abc import Mapping
from typing import Literal

import requests

from services.open_data import OPEN_DATA_USER_AGENT

_NOMINATIM_BASE_URL = "https://nominatim.openstreetmap.org/"
_MIN_INTERVAL_SECONDS = 1.0


class NominatimService:
    """Shared paced client for the Nominatim API."""

    _lock: threading.Lock = threading.Lock()
    _next_start: float = 0.0

    @classmethod
    def get(
        cls,
        path: Literal["search", "lookup", "reverse"],
        params: Mapping[str, str | int | float],
        timeout: float,
    ) -> object:
        with cls._lock:
            now = time.monotonic()
            start = max(now, cls._next_start)
            cls._next_start = start + _MIN_INTERVAL_SECONDS
        wait = start - now
        if wait > 0:
            time.sleep(wait)
        response = requests.get(
            f"{_NOMINATIM_BASE_URL}{path}",
            params=params,
            headers={"User-Agent": OPEN_DATA_USER_AGENT},
            timeout=timeout,
        )
        response.raise_for_status()
        payload: object = response.json()
        return payload
