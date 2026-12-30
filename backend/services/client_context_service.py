import logging
from typing import cast

import requests

from models.telemetry import Telemetry
from services.nominatim_service import NominatimService
from services.telemetry_service import TelemetryService

_NOMINATIM_TIMEOUT_S = 3


class ClientContextService:
    """Save-side client context: Nominatim location resolution + telemetry write."""

    def _resolve_location_name(self, lat: float, lon: float) -> str | None:
        try:
            params: dict[str, str | float] = {
                "lat": lat,
                "lon": lon,
                "format": "json",
                "accept-language": "en",
                "addressdetails": 1,
            }
            place = cast(dict[str, object], NominatimService.get(
                "reverse",
                params,
                _NOMINATIM_TIMEOUT_S,
            ))
            if not place:
                return None
            if (error := place.get("error")) is not None:
                if error != "Unable to geocode":
                    logging.warning(f"[CLIENT CONTEXT] Nominatim error: {error}")
                return None
            address = cast(dict[str, object], place.get("address", {}))
            city = cast(str, address.get("city") or address.get("town") or
                    address.get("municipality") or address.get("county") or
                    address.get("state_district") or "")
            country = cast(str, address.get("country", ""))
            if city and country:
                return f"{city}, {country}"
            if country:
                return country
        except requests.RequestException as e:
            logging.warning(f"[CLIENT CONTEXT] Nominatim request failed: {e}")
        except (KeyError, ValueError, AttributeError) as e:
            logging.debug(f"[CLIENT CONTEXT] Failed to resolve location: {e}")
        except Exception as e:
            logging.warning(f"[CLIENT CONTEXT] Unexpected error resolving location: {e}")
        return None

    def save(self, ctx: dict[str, object], user_id: int) -> None:
        cached = TelemetryService.read(user_id)

        if location := cast(dict[str, object], ctx.get("location")):
            self._update_location_name(ctx, cached, location)
        elif cached.location:
            self._restore_cached_location(ctx, cached)

        TelemetryService.write(user_id, ctx)

        logging.debug(f"[CLIENT CONTEXT] Saved context, "
                     f"device={cast(dict[str, object], ctx.get('device') or {}).get('class')}")

    def _update_location_name(self, ctx: dict[str, object], cached: Telemetry,
                              location: dict[str, object]) -> None:
        cached_location = cast(dict[str, object], cached.location or {})
        lat_changed = abs(cast(float, location.get("lat", 0)) - cast(float, cached_location.get("lat", 0))) > 0.05
        lon_changed = abs(cast(float, location.get("lon", 0)) - cast(float, cached_location.get("lon", 0))) > 0.05

        no_cached_name = cached.location_name is None
        cached_stale = cached.location_name_stale

        if lat_changed or lon_changed or no_cached_name or cached_stale:
            self._refresh_location_name(ctx, cached, location)
            return
        self._copy_cached_location_name(ctx, cached)

    def _refresh_location_name(self, ctx: dict[str, object], cached: Telemetry,
                               location: dict[str, object]) -> None:
        location_name = self._resolve_location_name(cast(float, location["lat"]), cast(float, location["lon"]))
        if location_name:
            ctx["location_name"] = location_name
            ctx.pop("_location_name_stale", None)
            logging.debug(f"[CLIENT CONTEXT] Resolved location: {location_name}")
            return
        self._copy_cached_location_name(ctx, cached)
        ctx["_location_name_stale"] = True
        logging.debug("[CLIENT CONTEXT] Location resolve failed, marked stale for retry")

    def _restore_cached_location(self, ctx: dict[str, object], cached: Telemetry) -> None:
        ctx["location"] = cached.location
        self._copy_cached_location_name(ctx, cached)
        if cached.location_name_stale:
            ctx["_location_name_stale"] = True

    def _copy_cached_location_name(self, ctx: dict[str, object], cached: Telemetry) -> None:
        if cached.location_name is not None:
            ctx["location_name"] = cached.location_name
