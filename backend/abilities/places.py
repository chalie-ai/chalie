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
        if kind != "sights" and "=" not in kind:
            return self._invalid_kind()
        try:
            centre = self._centre(params)
            if isinstance(centre, ToolResult):
                return centre
            lat = cast("float", centre["lat"])
            lon = cast("float", centre["lon"])
            if kind == "sights":
                places = PlaceService.sights(lat, lon)
                details_loaded = True
            else:
                places, details_loaded = PlaceService.of_kind(kind, lat, lon)
        except requests.RequestException as exc:
            logger.warning(f"[PLACES] places lookup failed: {exc}")
            return ToolResult.err(
                "The places service did not answer.",
                code="provider-unreachable",
                hint="try again shortly.",
            )
        except ValueError:
            return self._invalid_kind()
        if not places:
            return ToolResult.no_results(hint="try another tag or another place")
        payload: dict[str, object] = {
            "near": cast("str", centre["name"]),
            "places": places,
        }
        if not details_loaded:
            payload["note"] = "Hours, phones and websites did not load."
        return ToolResult.ok(payload)

    def _invalid_kind(self) -> ToolResult:
        return ToolResult.err(
            "'kind' must be 'sights' or an OpenStreetMap tag.",
            code="invalid-kind",
            hint="e.g. 'amenity=pharmacy'",
        )

    def _centre(self, params: PlacesParamsBag) -> ToolResult | dict[str, object]:
        mp = cast("MessageProcessor", self.mp)
        near = params.near
        if near:
            centre = PlaceService.locate(near)
        else:
            centre = PlaceService.here(mp.config.user_id)
        if centre is not None:
            return centre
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
