from typing import TYPE_CHECKING, ClassVar, cast

import requests

from abilities._ability import Ability
from abilities._places import resolve_places, service_unreachable
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.places_params_bag import PlacesParamsBag
from exceptions import MapRequestRefused, UnknownPlaceKind
from services.place_service import PlaceService
from services.sight_service import SightService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class PlacesAbility(Ability[PlacesParamsBag]):
    """Finds sights or one kind of place near a named location or the user's position."""

    PARAMS: ClassVar[type[ParamBag] | None] = PlacesParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("nearby", "sights")
    NAME: ClassVar[str] = "places"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.INFORMATION

    def get_summary(self) -> str:
        return "Find places near somewhere."

    def get_examples(self) -> list[str]:
        return [
            "find a pharmacy near me",
            "what sights are around here",
            "what is there to see in Rome",
            "coffee shops near the National Gallery",
            "is there a petrol station nearby",
            "restaurants within walking distance",
        ]

    def get_search_tooltip(self) -> str:
        return "places nearby"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.kind: {
                "type": "string",
                "description": "'sights', or a kind of place in OpenStreetMap's words, such as 'pharmacy', 'cafe' or 'fuel'.",
            },
            Keys.near: {
                "type": "string",
                "description": "Place name. Omit for the user's location.",
            },
        },
        "required": [Keys.kind],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: PlacesParamsBag) -> ToolResult:
        mp = cast("MessageProcessor", self.mp)
        resolved = resolve_places(
            [params.near], mp.config.user_id, "pass near, e.g. near=London"
        )
        if isinstance(resolved, ToolResult):
            return resolved
        centre = resolved[0]
        try:
            found = (
                SightService.near(centre)
                if params.kind == "sights"
                else PlaceService.of_kind(params.kind, centre)
            )
        except (requests.RequestException, MapRequestRefused) as exc:
            return service_unreachable("places", exc)
        except UnknownPlaceKind:
            return ToolResult.err(
                "'kind' must be 'sights' or a kind of place.",
                code="invalid-kind",
                hint="e.g. 'pharmacy'",
            )
        if not found.places:
            return ToolResult.no_results(hint="try another kind or another place")
        payload: dict[str, object] = {
            "near": centre.name,
            "places": found.places,
        }
        if found.details_failed:
            payload["note"] = "Hours, phones and websites did not load."
        return ToolResult.ok(payload)
