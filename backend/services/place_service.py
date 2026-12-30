import functools
import logging
import math
import time
from typing import ClassVar, Literal, NotRequired, TypedDict, cast

import requests

from services.nominatim_service import NominatimService
from services.open_data import OPEN_DATA_USER_AGENT
from services.telemetry_service import TelemetryService

logger = logging.getLogger(__name__)


class _NominatimAddress(TypedDict):
    city: NotRequired[str]
    town: NotRequired[str]
    village: NotRequired[str]
    municipality: NotRequired[str]


class _NominatimSearchHit(TypedDict):
    name: str
    display_name: str
    lat: str
    lon: str
    address: _NominatimAddress


class _NominatimLookupItem(TypedDict):
    osm_type: str
    osm_id: int
    extratags: NotRequired[dict[str, str] | None]


class _PhotonProperties(TypedDict):
    name: NotRequired[str]
    street: NotRequired[str]
    housenumber: NotRequired[str]
    city: NotRequired[str]
    osm_type: str
    osm_id: int


class _PhotonGeometry(TypedDict):
    coordinates: list[float]


class _PhotonFeature(TypedDict):
    properties: _PhotonProperties
    geometry: _PhotonGeometry


class _PhotonResponse(TypedDict):
    features: list[_PhotonFeature]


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


class PlaceService:
    """Looks up place locations, nearby amenities, and nearby sights from OpenStreetMap and Wikipedia."""

    PHOTON_URL: ClassVar[str] = "https://photon.komoot.io"
    WIKIPEDIA_API_URL: ClassVar[str] = "https://en.wikipedia.org/w/api.php"
    REQUEST_TIMEOUT_SECONDS: ClassVar[int] = 15
    SEARCH_LIMIT: ClassVar[int] = 1
    REVERSE_RADIUS_KM: ClassVar[int] = 5000
    REVERSE_LIMIT: ClassVar[int] = 50
    WIKI_RADIUS_M: ClassVar[int] = 1500
    WIKI_LIMIT: ClassVar[int] = 30
    WIKI_COORD_LIMIT: ClassVar[int] = 500
    WIKI_BUSY_RETRY_SECONDS: ClassVar[int] = 2
    EARTH_RADIUS_M: ClassVar[float] = 6371000.0
    COORDINATE_DECIMALS: ClassVar[int] = 5
    _OSM_TYPE_WORDS: ClassVar[dict[str, str]] = {
        "N": "node",
        "W": "way",
        "R": "relation",
    }

    @classmethod
    def locate(cls, name: str) -> dict[str, object] | None:
        return cls._locate_cached(name.strip().lower())

    @staticmethod
    @functools.lru_cache
    def _locate_cached(key: str) -> dict[str, object] | None:
        items = cast("list[_NominatimSearchHit]", NominatimService.get(
            "search",
            {
                "q": key,
                "limit": PlaceService.SEARCH_LIMIT,
                "format": "jsonv2",
                "accept-language": "en",
                "addressdetails": 1,
            },
            PlaceService.REQUEST_TIMEOUT_SECONDS,
        ))
        if not items:
            return None
        item = items[0]
        result: dict[str, object] = {
            "name": item["name"] or ", ".join(item["display_name"].split(", ")[:2]),
            "lat": round(float(item["lat"]), PlaceService.COORDINATE_DECIMALS),
            "lon": round(float(item["lon"]), PlaceService.COORDINATE_DECIMALS),
        }
        for field in ("city", "town", "village", "municipality"):
            value = item["address"].get(field)
            if value:
                result["city"] = value
                break
        return result

    @classmethod
    def here(cls, user_id: int) -> dict[str, object] | None:
        coordinates = TelemetryService.read(user_id).coordinates
        if coordinates is None:
            return None
        lat, lon = coordinates
        return {"name": "Your location", "lat": lat, "lon": lon}

    @classmethod
    def of_kind(
        cls, kind: str, lat: float, lon: float
    ) -> tuple[list[dict[str, object]], bool]:
        params: dict[str, str | int | float] = {
            "lat": lat,
            "lon": lon,
            "radius": cls.REVERSE_RADIUS_KM,
            "limit": cls.REVERSE_LIMIT,
            "osm_tag": f":{kind}",
            "lang": "en",
        }
        response = cls._photon_get("reverse", params)
        if response.status_code == 400:
            raise ValueError(f"Photon rejected the kind '{kind}': {response.text}")
        response.raise_for_status()
        features = cast("_PhotonResponse", response.json())["features"]
        details, details_loaded = cls._lookup_details(features)
        fallback_name = kind.replace("_", " ")
        entries = [
            cls._place_from_feature(feature, lat, lon, fallback_name, details)
            for feature in features
        ]
        entries.sort(key=lambda entry: entry[0])
        return [place for _, place in entries], details_loaded

    @classmethod
    def _photon_get(
        cls,
        path: Literal["api", "reverse"],
        params: dict[str, str | int | float],
    ) -> requests.Response:
        return requests.get(
            f"{cls.PHOTON_URL}/{path}",
            params=params,
            headers={"User-Agent": OPEN_DATA_USER_AGENT},
            timeout=cls.REQUEST_TIMEOUT_SECONDS,
        )

    @classmethod
    def _suggest(cls, name: str) -> str | None:
        try:
            response = cls._photon_get(
                "api",
                {"q": name, "limit": cls.SEARCH_LIMIT, "lang": "en"},
            )
            response.raise_for_status()
            features = cast("_PhotonResponse", response.json())["features"]
        except requests.RequestException as exc:
            logger.warning(f"[PLACES] Photon suggestion failed: {exc}")
            return None
        if not features:
            return None
        properties = features[0]["properties"]
        feature_name = properties.get("name")
        if not feature_name:
            return None
        city = properties.get("city")
        if city:
            return f"{feature_name}, {city}"
        return feature_name

    @classmethod
    def not_found_hint(cls, names: list[str]) -> str:
        found = [
            (name, suggestion)
            for name in names
            if (suggestion := cls._suggest(name)) is not None
        ]
        if not found:
            return (
                "add the city, or try the name in the country's own language, "
                "e.g. 'Galleria degli Uffizi, Florence'"
            )
        if len(names) == 1:
            return f"did you mean '{found[0][1]}'?"
        parts = ", ".join(
            f"'{suggestion}' for '{name}'" for name, suggestion in found
        )
        return f"did you mean {parts}?"

    @classmethod
    def sights(cls, lat: float, lon: float) -> list[dict[str, object]]:
        params: dict[str, str | int] = {
            "action": "query",
            "format": "json",
            "formatversion": "2",
            "generator": "search",
            "gsrsearch": f"nearcoord:{cls.WIKI_RADIUS_M}m,{lat},{lon}",
            "gsrlimit": cls.WIKI_LIMIT,
            "gsrqiprofile": "popular_inclinks_pv",
            "prop": "description|coordinates",
            "colimit": cls.WIKI_COORD_LIMIT,
        }
        payload = cls._wikipedia_search(params)
        query = payload.get("query")
        if query is None:
            return []
        entries: list[tuple[int, dict[str, object]]] = [
            (page["index"], cls._sight_from_page(page, lat, lon))
            for page in query["pages"]
        ]
        entries.sort(key=lambda entry: entry[0])
        return [sight for _, sight in entries]

    @classmethod
    def _wikipedia_search(cls, params: dict[str, str | int]) -> _WikipediaResponse:
        payload = cls._wikipedia_request(params)
        error = payload.get("error")
        if error is not None and error["code"] == "cirrussearch-too-busy-error":
            time.sleep(cls.WIKI_BUSY_RETRY_SECONDS)
            payload = cls._wikipedia_request(params)
            error = payload.get("error")
        if error is not None:
            raise requests.RequestException(error["info"])
        return payload

    @classmethod
    def _wikipedia_request(cls, params: dict[str, str | int]) -> _WikipediaResponse:
        response = requests.get(
            cls.WIKIPEDIA_API_URL,
            params=params,
            headers={"User-Agent": OPEN_DATA_USER_AGENT},
            timeout=cls.REQUEST_TIMEOUT_SECONDS,
        )
        response.raise_for_status()
        return cast("_WikipediaResponse", response.json())

    @staticmethod
    def _sight_from_page(page: _WikipediaPage, lat: float, lon: float) -> dict[str, object]:
        sight: dict[str, object] = {"name": page["title"]}
        description = page.get("description")
        if description:
            sight["about"] = description
        coordinates = page.get("coordinates")
        if coordinates:
            point = coordinates[0]
            point_lat = point["lat"]
            point_lon = point["lon"]
            sight["lat"] = round(point_lat, PlaceService.COORDINATE_DECIMALS)
            sight["lon"] = round(point_lon, PlaceService.COORDINATE_DECIMALS)
            sight["distance_m"] = PlaceService._distance_m(lat, lon, point_lat, point_lon)
        return sight

    @classmethod
    def _lookup_details(
        cls, features: list[_PhotonFeature]
    ) -> tuple[dict[str, dict[str, object]], bool]:
        osm_ids = [
            f"{feature['properties']['osm_type']}{feature['properties']['osm_id']}"
            for feature in features
        ]
        if not osm_ids:
            return {}, True
        try:
            items = cast("list[_NominatimLookupItem]", NominatimService.get(
                "lookup",
                {
                    "osm_ids": ",".join(osm_ids),
                    "extratags": 1,
                    "format": "jsonv2",
                    "accept-language": "en",
                },
                cls.REQUEST_TIMEOUT_SECONDS,
            ))
        except requests.RequestException as exc:
            logger.warning(f"[PLACES] Nominatim lookup failed: {exc}")
            return {}, False
        details: dict[str, dict[str, object]] = {}
        for item in items:
            key = f"{item['osm_type']}{item['osm_id']}"
            entry = cls._entry_from_lookup_item(item)
            if entry:
                details[key] = entry
        return details, True

    @staticmethod
    def _entry_from_lookup_item(item: _NominatimLookupItem) -> dict[str, object]:
        entry: dict[str, object] = {}
        extratags = item.get("extratags")
        if not extratags:
            return entry
        hours = extratags.get("opening_hours")
        if hours:
            entry["hours"] = hours
        phone = extratags.get("contact:phone") or extratags.get("phone")
        if phone:
            entry["phone"] = phone
        website = extratags.get("contact:website") or extratags.get("website")
        if website:
            entry["website"] = website
        return entry

    @classmethod
    def _place_from_feature(
        cls,
        feature: _PhotonFeature,
        lat: float,
        lon: float,
        fallback_name: str,
        details: dict[str, dict[str, object]],
    ) -> tuple[int, dict[str, object]]:
        properties = feature["properties"]
        place_lon, place_lat = feature["geometry"]["coordinates"]
        distance_m = cls._distance_m(lat, lon, place_lat, place_lon)
        place: dict[str, object] = {}
        name = properties.get("name") or fallback_name
        if name:
            place["name"] = name
        street = properties.get("street")
        housenumber = properties.get("housenumber")
        city = properties.get("city")
        street_part = " ".join(part for part in (street, housenumber) if part)
        address = ", ".join(part for part in (street_part, city) if part)
        if address:
            place["address"] = address
        place["lat"] = round(place_lat, cls.COORDINATE_DECIMALS)
        place["lon"] = round(place_lon, cls.COORDINATE_DECIMALS)
        place["distance_m"] = distance_m
        osm_type = properties["osm_type"]
        place.update(
            details.get(
                f"{cls._OSM_TYPE_WORDS.get(osm_type, osm_type)}{properties['osm_id']}", {}
            )
        )
        return (distance_m, place)

    @staticmethod
    def _distance_m(lat1: float, lon1: float, lat2: float, lon2: float) -> int:
        phi1 = math.radians(lat1)
        phi2 = math.radians(lat2)
        d_lambda = math.radians(lon2 - lon1)
        a = (
            math.sin((phi2 - phi1) / 2) ** 2
            + math.cos(phi1) * math.cos(phi2) * math.sin(d_lambda / 2) ** 2
        )
        return round(2 * PlaceService.EARTH_RADIUS_M * math.asin(math.sqrt(a)))
