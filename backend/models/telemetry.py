from __future__ import annotations

from typing import cast


class Telemetry:
    """Read-only view over the raw nested heartbeat dict."""

    def __init__(self, ctx: dict[str, object] | None = None) -> None:
        self._ctx: dict[str, object] = dict(ctx) if ctx else {}

    @property
    def locale(self) -> str | None:
        return self._str_field("locale")

    @property
    def language(self) -> str | None:
        return self._str_field("language")

    @property
    def currency(self) -> str | None:
        return self._str_field("currency")

    @property
    def location_name(self) -> str | None:
        return self._str_field("location_name")

    @property
    def location(self) -> dict[str, object] | None:
        return self._dict_field("location")

    @property
    def coordinates(self) -> tuple[float, float] | None:
        return self._point("location")

    @property
    def named_coordinates(self) -> tuple[float, float] | None:
        return self._point("_named_location")

    def as_dict(self) -> dict[str, object]:
        return self._ctx

    def _str_field(self, key: str) -> str | None:
        value = self._ctx.get(key)
        return value if isinstance(value, str) else None

    def _dict_field(self, key: str) -> dict[str, object] | None:
        value = self._ctx.get(key)
        return cast("dict[str, object]", value) if isinstance(value, dict) else None

    def _point(self, key: str) -> tuple[float, float] | None:
        field = self._dict_field(key)
        if field is None:
            return None
        lat = field.get("lat")
        lon = field.get("lon")
        if isinstance(lat, (int, float)) and isinstance(lon, (int, float)):
            return (lat, lon)
        return None
