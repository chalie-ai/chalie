import threading
import time
from collections.abc import Mapping
from typing import Literal

from services.open_data import OPEN_DATA_TIMEOUT_SECONDS, request_open_data

_NOMINATIM_BASE_URL = "https://nominatim.openstreetmap.org/"
_MIN_INTERVAL_SECONDS = 1.0

_SHARED_PARAMS: dict[str, str | int | float] = {
    "format": "jsonv2",
    "accept-language": "en",
    "addressdetails": 1,
}
_CITY_KEYS = ("city", "town", "village", "municipality", "county", "state_district")


class NominatimService:
    """Shared paced client for the Nominatim API."""

    _lock: threading.Lock = threading.Lock()
    _next_start: float = 0.0

    @staticmethod
    def city(address: Mapping[str, str]) -> str | None:
        return next((address[key] for key in _CITY_KEYS if address.get(key)), None)

    @classmethod
    def get(
        cls,
        path: Literal["search", "lookup", "reverse"],
        params: Mapping[str, str | int | float],
        timeout: float = OPEN_DATA_TIMEOUT_SECONDS,
    ) -> object:
        with cls._lock:
            now = time.monotonic()
            start = max(now, cls._next_start)
            cls._next_start = start + _MIN_INTERVAL_SECONDS
        wait = start - now
        if wait > 0:
            time.sleep(wait)
        return request_open_data(
            "GET",
            f"{_NOMINATIM_BASE_URL}{path}",
            params={**_SHARED_PARAMS, **params},
            timeout=timeout,
        )
