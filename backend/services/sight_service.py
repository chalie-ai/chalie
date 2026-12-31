import time
from typing import ClassVar, NotRequired, TypedDict, cast

import requests

from models.location import COORDINATE_DECIMALS, Location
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
    code: str
    info: str


class _WikipediaResponse(TypedDict):
    error: NotRequired[_WikipediaError]
    query: NotRequired[_WikipediaQuery]


class SightService:
    """Lists sights near a location from Wikipedia."""

    WIKIPEDIA_API_URL: ClassVar[str] = "https://en.wikipedia.org/w/api.php"
    WIKI_RADIUS_M: ClassVar[int] = 1500
    WIKI_LIMIT: ClassVar[int] = 30
    WIKI_COORD_LIMIT: ClassVar[int] = 500
    WIKI_BUSY_RETRY_SECONDS: ClassVar[int] = 2

    @classmethod
    def near(cls, centre: Location) -> list[Place]:
        params: dict[str, str | int] = {
            "action": "query",
            "format": "json",
            "formatversion": "2",
            "generator": "search",
            "gsrsearch": f"nearcoord:{cls.WIKI_RADIUS_M}m,{centre.lat},{centre.lon}",
            "gsrlimit": cls.WIKI_LIMIT,
            "gsrqiprofile": "popular_inclinks_pv",
            "prop": "description|coordinates",
            "colimit": cls.WIKI_COORD_LIMIT,
        }
        payload = cls._wikipedia_search(params)
        query = payload.get("query")
        if query is None:
            return []
        pages = sorted(query["pages"], key=lambda page: page["index"])
        return [cls._place_from_page(page, centre) for page in pages]

    @classmethod
    def _fetch(cls, params: dict[str, str | int]) -> _WikipediaResponse:
        response = request_open_data("GET", cls.WIKIPEDIA_API_URL, params=params)
        response.raise_for_status()
        return cast("_WikipediaResponse", response.json())

    @classmethod
    def _wikipedia_search(cls, params: dict[str, str | int]) -> _WikipediaResponse:
        payload = cls._fetch(params)
        error = payload.get("error")
        if error is not None and error["code"] == "cirrussearch-too-busy-error":
            time.sleep(cls.WIKI_BUSY_RETRY_SECONDS)
            payload = cls._fetch(params)
            error = payload.get("error")
        if error is not None:
            raise requests.RequestException(error["info"])
        return payload

    @staticmethod
    def _place_from_page(page: _WikipediaPage, centre: Location) -> Place:
        place: Place = {"name": page["title"]}
        description = page.get("description")
        if description:
            place["about"] = description
        coordinates = page.get("coordinates")
        if coordinates:
            point = coordinates[0]
            place["lat"] = round(point["lat"], COORDINATE_DECIMALS)
            place["lon"] = round(point["lon"], COORDINATE_DECIMALS)
            place["distance_m"] = centre.distance_m(point["lat"], point["lon"])
        return place
