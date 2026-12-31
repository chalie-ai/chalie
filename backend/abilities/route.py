import re
from typing import TYPE_CHECKING, ClassVar, cast

import requests

from abilities._ability import Ability
from abilities._places import resolve_places, service_unreachable
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from configs.enums.travel_mode import TravelMode
from contracts.params.param_bag import ParamBag
from contracts.params.route_params_bag import RouteParamsBag
from models.location import Location
from models.route_leg import RouteLeg
from services.route_service import RouteService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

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
        mp = cast("MessageProcessor", self.mp)
        resolved = resolve_places(
            params.stops, mp.config.user_id, "start from a named place"
        )
        if isinstance(resolved, ToolResult):
            return resolved
        try:
            route = RouteService.route(resolved, params.by, params.keep_order)
        except requests.RequestException as exc:
            return service_unreachable("route", exc)
        except ValueError as exc:
            return ToolResult.err(
                str(exc),
                code="no-route",
                hint="check the stops or change 'by'",
            )
        stop_payloads: list[dict[str, object]] = [
            self._stop_payload(params.stops[index], resolved[index], leg)
            for index, leg in zip(route.order, [None, *route.legs])
        ]
        payload: dict[str, object] = {
            "by": params.by.value,
            "distance_m": route.distance_m,
            "minutes": route.minutes,
        }
        if not route.order_found:
            payload["note"] = (
                "The best order could not be worked out. The stops are in the order given."
            )
        payload["stops"] = stop_payloads
        return ToolResult.ok(
            payload,
            rich={
                "id": self._card_id(params.by, [resolved[index] for index in route.order]),
                **payload,
                "line": route.line,
            },
        )

    @staticmethod
    def _card_id(by: TravelMode, stops: list[Location]) -> str:
        coords = [f"{stop.lat},{stop.lon}" for stop in stops]
        return " ".join([by.value, coords[0], *sorted(coords[1:-1]), coords[-1]])

    @staticmethod
    def _stop_payload(
        text: str, location: Location, leg: RouteLeg | None
    ) -> dict[str, object]:
        exact = text.strip().lower() == "here" or _COORDINATE_STOP.fullmatch(text)
        shown = location.name if exact else text
        entry: dict[str, object] = {"name": shown}
        if location.name.lower() not in (shown.lower(), shown.split(",")[0].lower()):
            entry["found"] = location.name
        if location.city:
            entry["city"] = location.city
        entry["lat"] = location.lat
        entry["lon"] = location.lon
        if leg is not None:
            entry["distance_m"] = leg.distance_m
            entry["minutes"] = leg.minutes
        return entry
