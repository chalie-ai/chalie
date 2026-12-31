import logging
from typing import ClassVar, NotRequired, TypedDict, cast

import requests

from exceptions import MapRequestRefused
from models.found_places import FoundPlaces
from models.location import Location
from models.place import Place
from services.nominatim_service import NominatimService
from services.open_data import request_open_data
from services.telemetry_service import TelemetryService

logger = logging.getLogger(__name__)


class _NominatimAddress(TypedDict):
    city: NotRequired[str]
    town: NotRequired[str]
    village: NotRequired[str]
    municipality: NotRequired[str]
    house_number: NotRequired[str]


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


class PlaceService:
    """Looks up place locations and one kind of place nearby from OpenStreetMap."""

    PHOTON_URL: ClassVar[str] = "https://photon.komoot.io"
    SEARCH_LIMIT: ClassVar[int] = 1
    REVERSE_RADIUS_KM: ClassVar[int] = 5000
    REVERSE_LIMIT: ClassVar[int] = 50
    _located: ClassVar[dict[str, Location]] = {}

    @classmethod
    def locate(cls, name: str) -> Location | None:
        key = name.strip().lower()
        if key not in cls._located:
            items = cast(
                "list[_NominatimSearchHit]",
                NominatimService.get(
                    "search",
                    {
                        "q": key,
                        "limit": cls.SEARCH_LIMIT,
                        "format": "jsonv2",
                        "accept-language": "en",
                        "addressdetails": 1,
                    },
                ),
            )
            if items:
                item = items[0]
                address = item["address"]
                city = (
                    address.get("city")
                    or address.get("town")
                    or address.get("village")
                    or address.get("municipality")
                )
                cls._located[key] = Location(
                    name=item["name"] or cls._fallback_name(item),
                    lat=float(item["lat"]),
                    lon=float(item["lon"]),
                    city=city,
                )
        return cls._located.get(key)

    @classmethod
    def here(cls, user_id: int) -> Location | None:
        coordinates = TelemetryService.read(user_id).coordinates
        if coordinates is None:
            return None
        lat, lon = coordinates
        return Location(name="Your location", lat=lat, lon=lon)

    @classmethod
    def of_kind(cls, kind: str, centre: Location) -> FoundPlaces:
        params: dict[str, str | int | float] = {
            "lat": centre.lat,
            "lon": centre.lon,
            "radius": cls.REVERSE_RADIUS_KM,
            "limit": cls.REVERSE_LIMIT,
            "osm_tag": f":{kind}",
            "lang": "en",
        }
        payload = cast(
            "_PhotonResponse",
            request_open_data(
                "GET", f"{cls.PHOTON_URL}/reverse", params=params, read_refusal=True
            ),
        )
        if "features" not in payload:
            raise MapRequestRefused(f"Photon refused the kind '{kind}'")
        features = payload["features"]
        details = cls._lookup_details(features)
        fallback_name = kind.replace("_", " ")
        places = [
            cls._place_from_feature(feature, centre, fallback_name, details or {})
            for feature in features
        ]
        places.sort(key=lambda place: place["distance_m"])
        return FoundPlaces(places=places, details_failed=details is None)

    @classmethod
    def suggest(cls, name: str) -> str | None:
        try:
            features = cast(
                "_PhotonResponse",
                request_open_data(
                    "GET",
                    f"{cls.PHOTON_URL}/api",
                    params={"q": name, "limit": cls.SEARCH_LIMIT, "lang": "en"},
                ),
            )["features"]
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

    @staticmethod
    def _fallback_name(item: _NominatimSearchHit) -> str:
        parts = item["display_name"].split(", ")[:2]
        if item["address"].get("house_number"):
            return " ".join(parts)
        return ", ".join(parts)

    @classmethod
    def _lookup_details(
        cls, features: list[_PhotonFeature]
    ) -> dict[str, dict[str, str]] | None:
        osm_ids = [
            cls._osm_key(
                feature["properties"]["osm_type"], feature["properties"]["osm_id"]
            )
            for feature in features
        ]
        if not osm_ids:
            return {}
        try:
            items = cast("list[_NominatimLookupItem]", NominatimService.get(
                "lookup",
                {
                    "osm_ids": ",".join(osm_ids),
                    "extratags": 1,
                    "format": "jsonv2",
                    "accept-language": "en",
                },
            ))
        except requests.RequestException as exc:
            logger.warning(f"[PLACES] Nominatim lookup failed: {exc}")
            return None
        details: dict[str, dict[str, str]] = {}
        for item in items:
            extratags = item.get("extratags")
            if extratags:
                details[cls._osm_key(item["osm_type"], item["osm_id"])] = extratags
        return details

    @staticmethod
    def _osm_key(osm_type: str, osm_id: int) -> str:
        return f"{osm_type[:1].upper()}{osm_id}"

    @staticmethod
    def _place_from_feature(
        feature: _PhotonFeature,
        centre: Location,
        fallback_name: str,
        details: dict[str, dict[str, str]],
    ) -> Place:
        properties = feature["properties"]
        place_lon, place_lat = feature["geometry"]["coordinates"]
        place: Place = {"name": properties.get("name") or fallback_name}
        street = properties.get("street")
        housenumber = properties.get("housenumber")
        city = properties.get("city")
        street_part = " ".join(part for part in (street, housenumber) if part)
        address = ", ".join(part for part in (street_part, city) if part)
        if address:
            place["address"] = address
        spot = Location(place["name"], place_lat, place_lon)
        place["lat"] = spot.lat
        place["lon"] = spot.lon
        place["distance_m"] = centre.distance_m(spot)
        osm_key = PlaceService._osm_key(properties["osm_type"], properties["osm_id"])
        extras = details.get(osm_key)
        if extras:
            hours = extras.get("opening_hours")
            if hours:
                place["hours"] = hours
            phone = extras.get("contact:phone") or extras.get("phone")
            if phone:
                place["phone"] = phone
            website = extras.get("contact:website") or extras.get("website")
            if website:
                place["website"] = website
        return place
