import logging
from typing import cast

import requests

from models.telemetry import Telemetry
from services.nominatim_service import NominatimService
from services.telemetry_service import TelemetryService

_NOMINATIM_TIMEOUT_S = 3
_SAME_CITY_DEGREES = 0.05


class ClientContextService:
    """Save-side client context: Nominatim location resolution + telemetry write."""

    def _resolve_location_name(self, lat: float, lon: float) -> str | None:
        try:
            place = cast(dict[str, object], NominatimService.get(
                "reverse",
                {"lat": lat, "lon": lon},
                _NOMINATIM_TIMEOUT_S,
            ))
            if not place:
                return None
            if (error := place.get("error")) is not None:
                if error != "Unable to geocode":
                    logging.warning(f"[CLIENT CONTEXT] Nominatim error: {error}")
                return None
            address = cast(dict[str, str], place.get("address", {}))
            city = NominatimService.city(address)
            country = address.get("country")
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
    def _near(a: tuple[float, float] | None, b: tuple[float, float] | None) -> bool:
        return a is not None and b is not None and all(abs(x - y) <= _SAME_CITY_DEGREES for x, y in zip(a, b))

    def save(self, ctx: dict[str, object], user_id: int) -> None:
        cached = TelemetryService.read(user_id)
        if not ctx.get("location") and cached.location:
            ctx["location"] = cached.location

        position = Telemetry(ctx).coordinates
        keeps_name = self._near(position, cached.named_coordinates)
        if keeps_name:
            ctx["location_name"] = cached.location_name
            ctx["_named_location"] = cached.as_dict()["_named_location"]

        TelemetryService.write(user_id, ctx)
        logging.debug(f"[CLIENT CONTEXT] Saved context, "
                     f"device={cast(dict[str, object], ctx.get('device') or {}).get('class')}")

        if position is None or keeps_name:
            return

        name = self._resolve_location_name(*position)
        latest = TelemetryService.read(user_id)
        if name is not None and latest.coordinates == position:
            TelemetryService.write(user_id, {
                **latest.as_dict(),
                "location_name": name,
                "_named_location": latest.location,
            })
