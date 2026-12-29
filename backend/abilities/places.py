import logging
from typing import TYPE_CHECKING, ClassVar, cast

import requests

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.places_params_bag import PlacesParamsBag
from services.place_service import PlaceService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)


class PlacesAbility(Ability[PlacesParamsBag]):
    """Finds sights or OpenStreetMap-tagged places near a named location or the user's position."""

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
            "where's the closest supermarket",
            "restaurants within walking distance",
            "what is there to see in Rome",
            "coffee shops near the National Gallery",
            "is there a petrol station nearby",
            "nearest cash machine",
            "parks around here",
            "tourist attractions in this area",
            "playgrounds nearby",
        ]

    def get_search_tooltip(self) -> str:
        return "places nearby"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.kind: {
                "type": "string",
                "description": "'sights', or an OpenStreetMap tag such as 'amenity=pharmacy'.",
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
        kind = params.kind
        near = params.near
        if kind != "sights" and "=" not in kind:
            return ToolResult.err(
                "'kind' must be 'sights' or an OpenStreetMap tag.",
                code="invalid-kind",
                hint="e.g. 'amenity=pharmacy'",
            )
        mp = cast("MessageProcessor", self.mp)
        try:
            if near:
                centre = PlaceService.locate(near)
            else:
                centre = PlaceService.here(mp.config.user_id)
            if centre is None:
                if near:
                    return ToolResult.err(
                        f"No place found for '{near}'.",
                        code="not-found",
                        hint="add the city, e.g. 'National Gallery, London'",
                    )
                return ToolResult.err(
                    "The user's location is not available.",
                    code="missing-location",
                    hint="pass near, e.g. near=London",
                )
            lat = cast("float", centre["lat"])
            lon = cast("float", centre["lon"])
            if kind == "sights":
                places = PlaceService.sights(lat, lon)
            else:
                places = PlaceService.of_kind(kind, lat, lon)
        except (requests.RequestException, ValueError) as exc:
            logger.warning(f"[PLACES] places lookup failed: {exc}")
            return ToolResult.err(
                "The places service did not answer.",
                code="provider-unreachable",
                hint="try again shortly.",
            )
        if not places:
            return ToolResult.no_results(hint="try another tag or another place")
        return ToolResult.ok({"near": cast("str", centre["name"]), "places": places})
