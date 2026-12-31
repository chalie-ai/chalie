import logging

import requests

from abilities._result import ToolResult
from exceptions import MapRequestRefused
from models.location import Location
from services.place_service import PlaceService

logger = logging.getLogger(__name__)


def resolve_places(
    names: list[str], user_id: int, location_hint: str
) -> list[Location] | ToolResult:
    locations: list[Location] = []
    missing: list[str] = []
    try:
        for name in names:
            if name.strip().lower() == "here":
                place = PlaceService.here(user_id)
                if place is None:
                    return ToolResult.err(
                        "The user's location is not available.",
                        code="missing-location",
                        hint=location_hint,
                    )
            else:
                place = PlaceService.locate(name)
                if place is None:
                    missing.append(name)
                    continue
            locations.append(place)
    except requests.RequestException as exc:
        return service_unreachable("places", exc)
    if missing:
        missing = list(dict.fromkeys(missing))
        quoted = ", ".join(f"'{name}'" for name in missing)
        return ToolResult.err(
            f"No place found for {quoted}.",
            code="not-found",
            hint=_not_found_hint(missing),
        )
    return locations


def service_unreachable(
    service: str, exc: requests.RequestException | MapRequestRefused
) -> ToolResult:
    logger.warning(f"[PLACES] {service} service did not answer: {exc}")
    return ToolResult.err(
        f"The {service} service did not answer.",
        code="provider-unreachable",
        hint="try again shortly.",
    )


def _not_found_hint(names: list[str]) -> str:
    found = [
        (name, suggestion)
        for name in names
        if (suggestion := PlaceService.suggest(name)) is not None
    ]
    if not found:
        return (
            "add the city, or try the name in the country's own language, "
            "e.g. 'Galleria degli Uffizi, Florence'"
        )
    if len(names) == 1:
        return f"did you mean '{found[0][1]}'?"
    parts = ", ".join(f"'{suggestion}' for '{name}'" for name, suggestion in found)
    return f"did you mean {parts}?"
