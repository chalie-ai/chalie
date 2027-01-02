import logging

import requests

from abilities._result import ToolResult
from exceptions import MapRequestRefused
from models.location import Location
from services.place_service import PlaceService

logger = logging.getLogger(__name__)


def resolve_place(name: str, user_id: int, location_hint: str) -> Location | ToolResult:
    if name.strip().lower() == "here":
        return PlaceService.here(user_id) or ToolResult.err(
            "The user's location is not available.",
            code="missing-location",
            hint=location_hint,
        )
    try:
        place = PlaceService.locate(name)
    except requests.RequestException as exc:
        return service_unreachable("places", exc)
    if place is not None:
        return place
    suggestion = PlaceService.suggest(name)
    return ToolResult.err(
        f"No place found for '{name}'.",
        code="not-found",
        hint=f"did you mean '{suggestion}'?" if suggestion else (
            "add the city, or try the name in the country's own language, "
            "e.g. 'Galleria degli Uffizi, Florence'"
        ),
    )


def service_unreachable(
    service: str, exc: requests.RequestException | MapRequestRefused
) -> ToolResult:
    logger.warning(f"[PLACES] {service} service did not answer: {exc}")
    return ToolResult.err(
        f"The {service} service did not answer.",
        code="provider-unreachable",
        hint="try again shortly.",
    )
