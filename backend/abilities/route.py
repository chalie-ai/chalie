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

_COORDINATE_STOP = re.compile(r"\s*-?\d+(?:\.\d+)?\s*,\s*-?\d+(?:\.\d+)?\s*")


class RouteAbility(Ability[RouteParamsBag]):
    """Plans a route between places and shows it to the user."""

    PARAMS: ClassVar[type[ParamBag] | None] = RouteParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("directions", "walking tour", "map")
    NAME: ClassVar[str] = "route"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.INFORMATION
    CARD_OBJECT: ClassVar[tuple[str, ...]] = ("id",)

    def get_summary(self) -> str:
        return "Make a route between places. When this tool is called, the route is automatically shown to the user."

    def get_examples(self) -> list[str]:
        return [
            "make me a walking tour of London",
            "how do I get from the station to the museum",
            "how long does it take to walk to the castle",
            "how far is it by bike to the beach",
            "driving directions to the airport",
            "show me the way on a map",
        ]

    def get_search_tooltip(self) -> str:
        return "routes and walking tours"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.stops: {
                "type": "array",
                "items": {"type": "string"},
                "description": "Place names, such as 'National Gallery, London'. The first is the start and the last is the end. 'here' is the user's location.",
            },
            Keys.keep_order: {
                "type": "boolean",
                "description": "true keeps the stops in this order, for when the user wants it or a time matters. Default false: the best order is worked out.",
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
        if len(params.stops) < 2:
            return ToolResult.err(
                "A route needs at least 2 stops.",
                code="too-few-stops",
                hint="use 'here' for the user's location",
            )
        by = params.by.lower()
        if by not in RouteService.MODES:
            return ToolResult.err(
                "'by' must be walk, cycle or drive.",
                code="invalid-by",
                valid=RouteService.MODES,
            )
        resolved = self._resolve_stops(params)
        if isinstance(resolved, ToolResult):
            return resolved
        route = self._get_route(resolved, by, params.keep_order)
        if isinstance(route, ToolResult):
            return route
        legs = cast("list[dict[str, object]]", route["legs"])
        order = cast("list[int]", route["order"])
        resolved = [resolved[i] for i in order]
        stop_payloads: list[dict[str, object]] = []
        for i, (text, place) in enumerate(resolved):
            leg = legs[i - 1] if i > 0 else None
            stop_payloads.append(self._stop_payload(text, place, leg))
        payload: dict[str, object] = {
            "by": by,
            "distance_m": route["distance_m"],
            "minutes": route["minutes"],
        }
        if not route["order_found"]:
            payload["note"] = (
                "The best order could not be worked out. The stops are in the order given."
            )
        payload["stops"] = stop_payloads
        return ToolResult.ok(
            payload,
            rich={"id": self._card_id(by, resolved), **payload, "line": route["line"]},
        )

    @staticmethod
    def _card_id(by: str, resolved: list[tuple[str, dict[str, object]]]) -> str:
        coords = [f"{place['lat']},{place['lon']}" for _, place in resolved]
        return " ".join([by, coords[0], *sorted(coords[1:-1]), coords[-1]])

    def _resolve_stops(
        self, params: RouteParamsBag
    ) -> list[tuple[str, dict[str, object]]] | ToolResult:
        mp = cast("MessageProcessor", self.mp)
        user_id = mp.config.user_id
        resolved: list[tuple[str, dict[str, object]]] = []
        missing: list[str] = []
        try:
            for stop in params.stops:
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
        except requests.RequestException as exc:
            logger.warning(f"[ROUTE] place lookup failed: {exc}")
            return ToolResult.err(
                "The places service did not answer.",
                code="provider-unreachable",
                hint="try again shortly.",
            )
        if missing:
            missing = list(dict.fromkeys(missing))
            names = ", ".join(f"'{name}'" for name in missing)
            return ToolResult.err(
                f"No place found for {names}.",
                code="not-found",
                hint=PlaceService.not_found_hint(missing),
            )
        return resolved

    def _get_route(
        self,
        resolved: list[tuple[str, dict[str, object]]],
        by: str,
        keep_order: bool,
    ) -> dict[str, object] | ToolResult:
        points = [
            (cast("float", place["lat"]), cast("float", place["lon"]))
            for _, place in resolved
        ]
        try:
            return RouteService.route(points, by, keep_order)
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

    def _stop_payload(
        self, text: str, place: dict[str, object], leg: dict[str, object] | None
    ) -> dict[str, object]:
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
        if leg is not None:
            entry["distance_m"] = leg["distance_m"]
            entry["minutes"] = leg["minutes"]
        return entry
