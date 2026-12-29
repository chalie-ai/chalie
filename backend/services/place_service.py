import logging
import math
import threading
import time
from typing import ClassVar

import requests

from services.telemetry_service import TelemetryService

logger = logging.getLogger(__name__)


class PlaceService:
    """Looks up place locations, nearby amenities, and nearby sights from OpenStreetMap and Wikipedia."""

    NOMINATIM_SEARCH_URL: ClassVar[str] = "https://nominatim.openstreetmap.org/search"
    NOMINATIM_LOOKUP_URL: ClassVar[str] = "https://nominatim.openstreetmap.org/lookup"
    PHOTON_REVERSE_URL: ClassVar[str] = "https://photon.komoot.io/reverse"
    WIKIPEDIA_API_URL: ClassVar[str] = "https://en.wikipedia.org/w/api.php"
    REQUEST_TIMEOUT_SECONDS: ClassVar[int] = 15
    USER_AGENT: ClassVar[str] = "Chalie/1.0 (+https://chalie.ai)"
    SEARCH_LIMIT: ClassVar[int] = 1
    REVERSE_RADIUS_KM: ClassVar[int] = 5000
    REVERSE_LIMIT: ClassVar[int] = 50
    WIKI_RADIUS_M: ClassVar[int] = 1500
    WIKI_LIMIT: ClassVar[int] = 30
    WIKI_COORD_LIMIT: ClassVar[int] = 500
    NOMINATIM_MIN_INTERVAL_SECONDS: ClassVar[float] = 1.0
    WIKI_BUSY_RETRY_SECONDS: ClassVar[int] = 2
    EARTH_RADIUS_M: ClassVar[float] = 6371000.0
    COORDINATE_DECIMALS: ClassVar[int] = 5
    _OSM_TYPE_WORDS: ClassVar[dict[str, str]] = {
        "N": "node",
        "W": "way",
        "R": "relation",
    }
    _NOMINATIM_LOCK: ClassVar[threading.Lock] = threading.Lock()
    _NOMINATIM_LAST_CALL: ClassVar[float] = 0.0
    _LOCATE_CACHE: ClassVar[dict[str, dict[str, object]]] = {}

    @classmethod
    def locate(cls, name: str) -> dict[str, object] | None:
        key = name.strip().lower()
        if key in cls._LOCATE_CACHE:
            return cls._LOCATE_CACHE[key]
        response = cls._nominatim_get(
            cls.NOMINATIM_SEARCH_URL,
            {
                "q": name,
                "limit": cls.SEARCH_LIMIT,
                "format": "jsonv2",
                "accept-language": "en",
                "addressdetails": 1,
            },
        )
        items: list[dict[str, object]] = response.json()
        result: dict[str, object] | None = None
        if items:
            item = items[0]
            raw_name = item.get("name")
            display_name = item.get("display_name")
            raw_lat = item.get("lat")
            raw_lon = item.get("lon")
            if not isinstance(raw_lat, (str, int, float)) or not isinstance(raw_lon, (str, int, float)):
                raise ValueError("nominatim search result lacks coordinates")
            place_name = ""
            if isinstance(raw_name, str) and raw_name:
                place_name = raw_name
            elif isinstance(display_name, str) and display_name:
                place_name = display_name.split(",")[0]
            result = {
                "name": place_name,
                "lat": round(float(raw_lat), cls.COORDINATE_DECIMALS),
                "lon": round(float(raw_lon), cls.COORDINATE_DECIMALS),
            }
            raw_address = item.get("address")
            if isinstance(raw_address, dict):
                for field in ("city", "town", "village", "municipality"):
                    value = raw_address.get(field)
                    if isinstance(value, str) and value:
                        result["city"] = value
                        break
        if result is not None:
            cls._LOCATE_CACHE[key] = result
        return result

    @classmethod
    def here(cls, user_id: int) -> dict[str, object] | None:
        location = TelemetryService.read(user_id).location or {}
        lat = location.get("lat")
        lon = location.get("lon")
        if not isinstance(lat, (int, float)) or not isinstance(lon, (int, float)):
            return None
        return {"name": "Your location", "lat": lat, "lon": lon}

    @classmethod
    def of_kind(cls, tag: str, lat: float, lon: float) -> list[dict[str, object]]:
        params: dict[str, str | int | float] = {
            "lat": lat,
            "lon": lon,
            "radius": cls.REVERSE_RADIUS_KM,
            "limit": cls.REVERSE_LIMIT,
            "osm_tag": tag.replace("=", ":", 1),
            "lang": "en",
        }
        response = requests.get(
            cls.PHOTON_REVERSE_URL,
            params=params,
            headers={"User-Agent": cls.USER_AGENT},
            timeout=cls.REQUEST_TIMEOUT_SECONDS,
        )
        response.raise_for_status()
        payload: dict[str, object] = response.json()
        features = payload.get("features")
        if not isinstance(features, list) or not features:
            return []
        details = cls._lookup_details(features)
        fallback_name = tag.split("=", 1)[1].replace("_", " ") if "=" in tag else ""
        entries: list[tuple[int, dict[str, object]]] = []
        for feature in features:
            if not isinstance(feature, dict):
                continue
            entry = cls._place_from_feature(feature, lat, lon, fallback_name, details)
            if entry is not None:
                entries.append(entry)
        entries.sort(key=lambda entry: entry[0])
        return [place for _, place in entries]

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
        payload: dict[str, object] = {}
        for attempt in range(2):
            response = requests.get(
                cls.WIKIPEDIA_API_URL,
                params=params,
                headers={"User-Agent": cls.USER_AGENT},
                timeout=cls.REQUEST_TIMEOUT_SECONDS,
            )
            response.raise_for_status()
            payload = response.json()
            error = payload.get("error")
            if not isinstance(error, dict):
                break
            if error.get("code") != "cirrussearch-too-busy-error" or attempt == 1:
                info = error.get("info")
                raise ValueError(str(info) if isinstance(info, str) else "Wikipedia search failed")
            time.sleep(cls.WIKI_BUSY_RETRY_SECONDS)
        query = payload.get("query")
        if not isinstance(query, dict):
            return []
        pages = query.get("pages")
        if not isinstance(pages, list):
            return []
        entries: list[tuple[int, dict[str, object]]] = []
        for position, page in enumerate(pages):
            if not isinstance(page, dict):
                continue
            title = page.get("title")
            if not isinstance(title, str) or not title:
                continue
            sight: dict[str, object] = {"name": title}
            description = page.get("description")
            if isinstance(description, str) and description:
                sight["about"] = description
            coordinates = page.get("coordinates")
            if isinstance(coordinates, list) and coordinates and isinstance(coordinates[0], dict):
                point = coordinates[0]
                point_lat = point.get("lat")
                point_lon = point.get("lon")
                if isinstance(point_lat, (int, float)) and isinstance(point_lon, (int, float)):
                    sight["lat"] = round(float(point_lat), cls.COORDINATE_DECIMALS)
                    sight["lon"] = round(float(point_lon), cls.COORDINATE_DECIMALS)
                    sight["distance_m"] = cls._distance_m(lat, lon, float(point_lat), float(point_lon))
            index = page.get("index")
            rank = int(index) if isinstance(index, (int, float)) else position
            entries.append((rank, sight))
        entries.sort(key=lambda entry: entry[0])
        return [sight for _, sight in entries]

    @classmethod
    def _lookup_details(cls, features: list[object]) -> dict[str, dict[str, object]]:
        osm_ids: list[str] = []
        for feature in features:
            if not isinstance(feature, dict):
                continue
            properties = feature.get("properties")
            if not isinstance(properties, dict):
                continue
            osm_type = properties.get("osm_type")
            osm_id = properties.get("osm_id")
            if isinstance(osm_type, str) and osm_id is not None:
                osm_ids.append(f"{osm_type}{osm_id}")
        if not osm_ids:
            return {}
        try:
            response = cls._nominatim_get(
                cls.NOMINATIM_LOOKUP_URL,
                {
                    "osm_ids": ",".join(osm_ids),
                    "extratags": 1,
                    "format": "jsonv2",
                    "accept-language": "en",
                },
            )
            items: list[dict[str, object]] = response.json()
        except (requests.RequestException, ValueError) as exc:
            logger.warning(f"[PLACES] Nominatim lookup failed: {exc}")
            return {}
        details: dict[str, dict[str, object]] = {}
        for item in items:
            if not isinstance(item, dict):
                continue
            osm_type = item.get("osm_type")
            osm_id = item.get("osm_id")
            if not isinstance(osm_type, str) or osm_id is None:
                continue
            entry: dict[str, object] = {}
            extratags = item.get("extratags")
            if isinstance(extratags, dict):
                hours = extratags.get("opening_hours")
                if isinstance(hours, str) and hours:
                    entry["hours"] = hours
                phone = extratags.get("contact:phone") or extratags.get("phone")
                if isinstance(phone, str) and phone:
                    entry["phone"] = phone
                website = extratags.get("contact:website") or extratags.get("website")
                if isinstance(website, str) and website:
                    entry["website"] = website
            if entry:
                details[f"{osm_type}{osm_id}"] = entry
        return details

    @classmethod
    def _place_from_feature(
        cls,
        feature: dict[str, object],
        lat: float,
        lon: float,
        fallback_name: str,
        details: dict[str, dict[str, object]],
    ) -> tuple[int, dict[str, object]] | None:
        properties = feature.get("properties")
        if not isinstance(properties, dict):
            return None
        geometry = feature.get("geometry")
        coordinates = geometry.get("coordinates") if isinstance(geometry, dict) else None
        if not isinstance(coordinates, list) or len(coordinates) < 2:
            return None
        try:
            place_lon = float(coordinates[0])
            place_lat = float(coordinates[1])
        except (TypeError, ValueError):
            return None
        distance_m = cls._distance_m(lat, lon, place_lat, place_lon)
        place: dict[str, object] = {}
        name = properties.get("name")
        if isinstance(name, str) and name:
            place["name"] = name
        elif fallback_name:
            place["name"] = fallback_name
        street = properties.get("street")
        housenumber = properties.get("housenumber")
        city = properties.get("city")
        street_part = " ".join(part for part in [street, housenumber] if isinstance(part, str) and part)
        address = ", ".join(part for part in [street_part, city] if isinstance(part, str) and part)
        if address:
            place["address"] = address
        place["lat"] = round(place_lat, cls.COORDINATE_DECIMALS)
        place["lon"] = round(place_lon, cls.COORDINATE_DECIMALS)
        place["distance_m"] = distance_m
        osm_type = properties.get("osm_type")
        osm_id = properties.get("osm_id")
        if isinstance(osm_type, str) and osm_id is not None:
            word = cls._OSM_TYPE_WORDS.get(osm_type, osm_type)
            detail = details.get(f"{word}{osm_id}")
            if detail:
                for key in ("hours", "phone", "website"):
                    value = detail.get(key)
                    if value:
                        place[key] = value
        return (distance_m, place)

    @classmethod
    def _nominatim_get(cls, url: str, params: dict[str, str | int]) -> requests.Response:
        with cls._NOMINATIM_LOCK:
            wait = cls.NOMINATIM_MIN_INTERVAL_SECONDS - (time.monotonic() - cls._NOMINATIM_LAST_CALL)
            if wait > 0:
                time.sleep(wait)
            cls._NOMINATIM_LAST_CALL = time.monotonic()
            response = requests.get(
                url,
                params=params,
                headers={"User-Agent": cls.USER_AGENT},
                timeout=cls.REQUEST_TIMEOUT_SECONDS,
            )
            response.raise_for_status()
            return response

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
