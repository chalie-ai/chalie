from typing import ClassVar, NotRequired, TypedDict, cast

import requests

from models.found_places import FoundPlaces
from models.location import Location
from models.place import Place
from services.open_data import request_open_data


class _WikipediaCoordinates(TypedDict):
    lat: float
    lon: float


class _WikipediaPage(TypedDict):
    title: str
    index: int
    description: NotRequired[str]
    coordinates: NotRequired[list[_WikipediaCoordinates]]


class _WikipediaQuery(TypedDict):
    pages: list[_WikipediaPage]


class _WikipediaError(TypedDict):
    info: str


class _WikipediaResponse(TypedDict):
    error: NotRequired[_WikipediaError]
    query: NotRequired[_WikipediaQuery]


class SightService:
    """Lists sights near a location from Wikipedia."""

    WIKIPEDIA_API_URL: ClassVar[str] = "https://en.wikipedia.org/w/api.php"
    WIKI_RADIUS_M: ClassVar[int] = 1500
    WIKI_LIMIT: ClassVar[int] = 30

    @classmethod
    def near(cls, centre: Location) -> FoundPlaces:
        params: dict[str, str | int] = {
            "action": "query",
            "format": "json",
            "formatversion": "2",
            "generator": "search",
            "gsrsearch": f"nearcoord:{cls.WIKI_RADIUS_M}m,{centre.lat},{centre.lon}",
            "gsrlimit": cls.WIKI_LIMIT,
            "gsrqiprofile": "popular_inclinks_pv",
            "prop": "description|coordinates",
            "colimit": cls.WIKI_LIMIT,
        }
        payload = cast(
            "_WikipediaResponse",
            request_open_data("GET", cls.WIKIPEDIA_API_URL, params=params),
        )
        if "error" in payload:
            raise requests.RequestException(payload["error"]["info"])
        query = payload.get("query")
        if query is None:
            return FoundPlaces(places=[])
        pages = sorted(query["pages"], key=lambda page: page["index"])
        return FoundPlaces(
            places=[cls._place_from_page(page, centre) for page in pages]
        )

    @staticmethod
    def _place_from_page(page: _WikipediaPage, centre: Location) -> Place:
        place: Place = {"name": page["title"]}
        description = page.get("description")
        if description:
            place["about"] = description
        coordinates = page.get("coordinates")
        if coordinates:
            point = coordinates[0]
            spot = Location(place["name"], point["lat"], point["lon"])
            place["lat"] = spot.lat
            place["lon"] = spot.lon
            place["distance_m"] = centre.distance_m(spot)
        return place
