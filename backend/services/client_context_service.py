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

    @staticmethod
    def _unnamed_position(cached: Telemetry, current: Telemetry) -> tuple[float, float] | None:
        if (position := current.coordinates) is None:
            return None
        if cached.coordinates is None or cached.location_name is None or cached.location_name_stale:
            return position
        clat, clon = cached.coordinates
        return position if abs(position[0] - clat) > 0.05 or abs(position[1] - clon) > 0.05 else None

    def save(self, ctx: dict[str, object], user_id: int) -> None:
        cached = TelemetryService.read(user_id)
        if not ctx.get("location") and cached.location:
            ctx["location"] = cached.location
        if cached.location_name is not None:
            ctx["location_name"] = cached.location_name

        position = self._unnamed_position(cached, Telemetry(ctx))
        if position is not None:
            ctx["_location_name_stale"] = True

        TelemetryService.write(user_id, ctx)
        logging.debug(f"[CLIENT CONTEXT] Saved context, "
                     f"device={cast(dict[str, object], ctx.get('device') or {}).get('class')}")

        if position is not None and (name := self._resolve_location_name(*position)) is not None:
            latest = TelemetryService.read(user_id)
            if latest.coordinates == position:
                TelemetryService.write(user_id, {
                    **latest.as_dict(),
                    "location_name": name,
                    "_location_name_stale": False,
                })
