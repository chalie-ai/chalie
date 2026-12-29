import logging
import re
from typing import TYPE_CHECKING, ClassVar, cast

import requests

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.route_params_bag import RouteParamsBag
from services.place_service import PlaceService
from services.route_service import RouteService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_VALID_MODES = ("walk", "cycle", "drive")
_COORDINATE_STOP = re.compile(r"\s*-?\d+(?:\.\d+)?\s*,\s*-?\d+(?:\.\d+)?\s*")


class RouteAbility(Ability[RouteParamsBag]):
    """Plans a route between ordered places and shows it to the user."""

    PARAMS: ClassVar[type[ParamBag] | None] = RouteParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("directions", "walking tour", "map")
    NAME: ClassVar[str] = "route"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.INFORMATION

    def get_summary(self) -> str:
        return "Make a route between places. When this tool is called, the route is automatically shown to the user."

    def get_examples(self) -> list[str]:
        return [
            "make me a walking tour of London",
            "plan a walk past the main sights",
            "how do I get from the station to the museum",
            "how long does it take to walk to the castle",
            "how far is it by bike to the beach",
            "driving directions to the airport",
            "route between these places",
            "show me the way on a map",
            "sightseeing walk for this afternoon",
            "distance between two addresses",
        ]

    def get_search_tooltip(self) -> str:
        return "routes and walking tours"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.stops: {
                "type": "array",
                "items": {"type": "string"},
                "description": "Place names in order, such as 'National Gallery, London'. 'here' is the user's location.",
            },
            Keys.by: {
                "type": "string",
                "description": "walk, cycle or drive. Default walk.",
            },
        },
        "required": [Keys.stops],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: RouteParamsBag) -> ToolResult:
        stops = params.stops
        if len(stops) < 2:
            return ToolResult.err(
                "A route needs at least 2 stops.",
                code="too-few-stops",
                hint="use 'here' for the user's location",
            )
        by = params.by.lower()
        if by not in _VALID_MODES:
            return ToolResult.err(
                "'by' must be walk, cycle or drive.",
                code="invalid-by",
                valid=_VALID_MODES,
            )
        mp = cast("MessageProcessor", self.mp)
        user_id = mp.config.user_id
        resolved: list[tuple[str, dict[str, object]]] = []
        missing: list[str] = []
        try:
            for stop in stops:
                if stop.strip().lower() == "here":
                    place = PlaceService.here(user_id)
                    if place is None:
                        return ToolResult.err(
                            "The user's location is not available.",
                            code="missing-location",
                            hint="start from a named place",
                        )
                else:
                    place = PlaceService.locate(stop)
                    if place is None:
                        missing.append(stop)
                        continue
                resolved.append((stop, place))
        except (requests.RequestException, ValueError) as exc:
            logger.warning(f"[ROUTE] place lookup failed: {exc}")
            return ToolResult.err(
                "The places service did not answer.",
                code="provider-unreachable",
                hint="try again shortly.",
            )
        if missing:
            names = ", ".join(f"'{name}'" for name in missing)
            return ToolResult.err(
                f"No place found for {names}.",
                code="not-found",
                hint="add the city, e.g. 'National Gallery, London'",
            )
        points = [
            (cast("float", place["lat"]), cast("float", place["lon"]))
            for _, place in resolved
        ]
        try:
            result = RouteService.route(points, by)
        except requests.RequestException as exc:
            logger.warning(f"[ROUTE] routing failed: {exc}")
            return ToolResult.err(
                "The route service did not answer.",
                code="provider-unreachable",
                hint="try again shortly.",
            )
        except ValueError as exc:
            return ToolResult.err(
                str(exc),
                code="no-route",
                hint="check the stops or change 'by'",
            )
        legs = cast("list[dict[str, object]]", result["legs"])
        stop_payloads: list[dict[str, object]] = []
        for i, (text, place) in enumerate(resolved):
            exact = text.strip().lower() == "here" or _COORDINATE_STOP.fullmatch(text)
            entry: dict[str, object] = {
                "name": cast("str", place["name"]) if exact else text
            }
            if not exact:
                looked_up = cast("str", place["name"])
                if looked_up.lower() != text.split(",")[0].lower():
                    entry["found"] = looked_up
                city = place.get("city")
                if isinstance(city, str) and city:
                    entry["city"] = city
            entry["lat"] = place["lat"]
            entry["lon"] = place["lon"]
            if i > 0:
                leg = legs[i - 1]
                entry["distance_m"] = leg["distance_m"]
                entry["minutes"] = leg["minutes"]
            stop_payloads.append(entry)
        payload: dict[str, object] = {
            "by": by,
            "distance_m": result["distance_m"],
            "minutes": result["minutes"],
            "stops": stop_payloads,
            "line": result["line"],
        }
        return ToolResult.ok(payload, rich=payload)
