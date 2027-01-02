from dataclasses import asdict, replace
from typing import TYPE_CHECKING, ClassVar, cast

import requests

from abilities._ability import Ability
from abilities._places import resolve_place, service_unreachable
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.route_params_bag import STEP_FIELDS, RouteParamsBag
from exceptions import MapRequestRefused
from models.location import Location
from models.route import Route, RouteStop
from services.route_service import RouteService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class RouteAbility(Ability[RouteParamsBag]):
    """Plans a route between places and shows it to the user."""

    PARAMS: ClassVar[type[ParamBag] | None] = RouteParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("directions", "walking tour", "map")
    NAME: ClassVar[str] = "route"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.INFORMATION
    CARD_OBJECT: ClassVar[tuple[str, ...]] = ("id",)

    def get_summary(self) -> str:
        summary = (
            "Build a route one stop at a time. Check each place and the time left. "
            "Failed edits leave the route unchanged."
        )
        if self.mp is not None and self.mp.config.RENDERS_CARDS:
            summary += " Only show displays the map."
        return summary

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
            Keys.step: {
                "type": "string",
                "enum": list(STEP_FIELDS),
                "description": (
                    "Start with start and specify fixed_end. If true, set end next. Add inserts before a fixed end. "
                    "Use replace or remove to edit and show to finish."
                ),
            },
            Keys.fixed_end: {
                "type": "boolean",
                "description": "On start, true if the route must finish at a specific place, otherwise false.",
            },
            Keys.location: {
                "type": "string",
                "description": "One place with its city, or 'here' for the user's location. Required for start, end and add.",
            },
            Keys.position: {
                "type": "integer",
                "description": "Stop number in the latest result, starting at 1. Required for replace and remove.",
            },
            Keys.stop_minutes: {
                "type": "integer",
                "description": (
                    "Whole minutes at this stop. Required for start, end and add on timed routes. "
                    "Use 0 for no visit. Omit on replace to keep the visit time."
                ),
            },
            Keys.minutes_available: {
                "type": "integer",
                "description": "On start, give the user's time limit in minutes, including visits. Over-budget edits are refused.",
            },
            Keys.keep_order: {
                "type": "boolean",
                "description": (
                    "On start, true keeps stops in the order added. Otherwise the best order is worked out "
                    "between the first and last stops."
                ),
            },
            Keys.by: {
                "type": "string",
                "description": "On start, walk, cycle or drive. Default walk.",
            },
        },
        "required": [Keys.step],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: RouteParamsBag) -> ToolResult:
        mp = cast("MessageProcessor", self.mp)
        calls = mp.last_response.tool_calls if mp.last_response is not None else None
        if calls and sum(call["name"] == self.NAME for call in calls) > 1:
            target = params.location or params.position
            step = f"{params.step} ({target})" if target else params.step
            return ToolResult.err(
                f"Send {step} on its own and check the result before the next route step.",
                code="multiple-steps",
            )
        draft = mp.route_draft
        if draft and draft.fixed_end and len(draft.stops) == 1 and params.step in ("add", "show"):
            return ToolResult.err("Set the end first.", code="invalid-step")
        if params.step == "show":
            if draft is None or draft.line is None:
                return ToolResult.err("A map needs at least two distinct stops.", code="too-few-stops")
            return self._result(draft, show=mp.config.RENDERS_CARDS)
        try:
            edit = self._edit(draft, params, mp.config.user_id)
        except requests.RequestException as exc:
            return service_unreachable("route", exc)
        except MapRequestRefused as exc:
            return ToolResult.err(str(exc), code="no-route", hint="check the stops or start again with another travel mode")
        if isinstance(edit, ToolResult):
            return edit
        candidate, location = edit
        limit = candidate.minutes_available
        if limit is not None and candidate.total_minutes > limit:
            over = candidate.total_minutes - limit
            message = (
                f"{candidate.total_minutes} min total "
                f"({candidate.distance_m} m, {candidate.minutes} min travelling, "
                f"{candidate.total_minutes - candidate.minutes} min visiting), {over} min over budget. "
                "Route unchanged."
            )
            if draft is not None and draft.minutes_available is not None:
                message += f" {draft.minutes_available - draft.total_minutes} min left."
            if location is not None:
                message += f" Resolved place: {location.address or location.name}."
            return ToolResult.err(message, code="over-budget", minutes_over=over)
        mp.route_draft = candidate
        return self._result(candidate, show=False)

    @staticmethod
    def _edit(
        draft: Route | None, params: RouteParamsBag, user_id: int,
    ) -> tuple[Route, Location | None] | ToolResult:
        if params.step == "start":
            draft = Route([], params.by, params.keep_order, params.minutes_available, params.fixed_end)
        elif draft is None:
            return ToolResult.err("Start a route first.", code="no-route")
        if params.step == "end" and (not draft.fixed_end or len(draft.stops) != 1):
            return ToolResult.err("Only set end after start with fixed_end true.", code="invalid-step")
        if (
            draft.minutes_available is not None
            and params.step in ("start", "end", "add")
            and params.stop_minutes is None
        ):
            return ToolResult.err("Give stop_minutes, or 0 for no visit.", code="missing-params")
        stops = draft.stops.copy()
        index = params.position - 1 if params.position is not None else len(stops)
        if params.position is not None and index >= len(stops):
            return ToolResult.err("No stop at that position.", code="invalid-position")
        if params.step == "remove":
            if index == 0 or (draft.fixed_end and index == len(stops) - 1):
                return ToolResult.err("Replace the start or fixed end instead.", code="fixed-stop")
            stops.pop(index)
            location = None
        elif params.location is None:
            stops[index] = replace(stops[index], stop_minutes=cast(int, params.stop_minutes))
            return replace(draft, stops=stops), stops[index].location
        else:
            resolved = resolve_place(params.location, user_id, "use a named place")
            if isinstance(resolved, ToolResult):
                return resolved
            location = resolved
            minutes = params.stop_minutes
            if params.step == "replace":
                stops[index] = RouteStop(location, stops[index].stop_minutes if minutes is None else minutes)
            else:
                if params.step == "add" and draft.fixed_end:
                    index -= 1
                stops.insert(index, RouteStop(location, minutes or 0))
        plan = Route(stops, draft.by, draft.keep_order, draft.minutes_available, draft.fixed_end)
        return RouteService.route(plan), location

    @staticmethod
    def _result(route: Route, *, show: bool) -> ToolResult:
        payload: dict[str, object] = {
            "by": route.by.value,
            "distance_m": route.distance_m,
            "minutes": route.minutes,
            "total_minutes": route.total_minutes,
            "fixed_end": route.fixed_end,
        }
        if route.minutes_available is not None:
            payload["minutes_remaining"] = route.minutes_available - route.total_minutes
        if not route.order_found:
            payload["note"] = "The best order could not be worked out. The stops are in the order given."
        stops = []
        for position, stop in enumerate(route.stops, 1):
            item = {key: value for key, value in asdict(stop.location).items() if value is not None}
            item.update(position=position, stop_minutes=stop.stop_minutes)
            if position > 1:
                item.update(asdict(route.legs[position - 2]))
            stops.append(item)
        payload["stops"] = stops
        if not show:
            return ToolResult.ok(payload)
        coords = [f"{stop.location.lat},{stop.location.lon}" for stop in route.stops]
        card_id = " ".join([route.by.value, coords[0], *sorted(coords[1:-1]), coords[-1]])
        return ToolResult.ok(payload, rich={"id": card_id, **payload, "line": route.line})
