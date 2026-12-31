import logging
from typing import ClassVar, NamedTuple, NotRequired, TypedDict, cast

import requests

from configs.enums.travel_mode import TravelMode
from exceptions import MapRequestRefused
from models.location import Location
from models.route import Route
from models.route_leg import RouteLeg
from services.open_data import request_open_data

logger = logging.getLogger(__name__)


class _Leg(TypedDict):
    distance: float
    duration: float


class _Route(TypedDict):
    geometry: dict[str, object]
    legs: list[_Leg]


class _Waypoint(TypedDict):
    waypoint_index: int


class _RouteResponse(TypedDict):
    code: str
    message: NotRequired[str]
    routes: list[_Route]
    waypoints: list[_Waypoint]


class _Profile(NamedTuple):
    costing: str
    options: dict[str, float]
    backup: str
    backup_speed_kmh: float | None = None


class RouteService:
    """Plans routes in the best stop order, preferring Valhalla with OSRM as backup."""

    MAIN_URL: ClassVar[str] = "https://valhalla1.openstreetmap.de"
    BACKUP_URL: ClassVar[str] = "https://routing.openstreetmap.de"
    MIN_STOPS_TO_REORDER: ClassVar[int] = 4
    MAIN_MAX_STOPS: ClassVar[int] = 10
    WALK_SPEED_KMH: ClassVar[float] = 4.0
    _PROFILES: ClassVar[dict[TravelMode, _Profile]] = {
        TravelMode.WALK: _Profile(
            costing="pedestrian",
            options={
                "walking_speed": WALK_SPEED_KMH,
                "destination_only_penalty": 0,
                "ignore_oneways": True,
            },
            backup="foot",
            backup_speed_kmh=WALK_SPEED_KMH,
        ),
        TravelMode.CYCLE: _Profile(costing="bicycle", options={}, backup="bike"),
        TravelMode.DRIVE: _Profile(costing="auto", options={}, backup="car"),
    }

    @classmethod
    def route(cls, stops: list[Location], mode: TravelMode, keep_order: bool) -> Route:
        profile = cls._PROFILES[mode]
        order_found = True
        if not keep_order and len(stops) >= cls.MIN_STOPS_TO_REORDER:
            try:
                stops = cls._best_order(stops, profile)
            except (requests.RequestException, MapRequestRefused) as exc:
                logger.warning(
                    f"[ROUTE] best order failed for mode '{mode.value}': {exc}"
                )
                order_found = False
        if len(stops) <= cls.MAIN_MAX_STOPS:
            try:
                return cls._build(cls._main(stops, profile), stops, order_found)
            except requests.RequestException as exc:
                logger.warning(
                    f"[ROUTE] Valhalla failed for mode '{mode.value}': {exc}"
                )
        return cls._build(
            cls._backup(stops, profile), stops, order_found, profile.backup_speed_kmh
        )

    @classmethod
    def _main(cls, stops: list[Location], profile: _Profile) -> _Route:
        payload = cls._read(
            request_open_data(
                "POST",
                f"{cls.MAIN_URL}/route",
                json={
                    "locations": [
                        {"lat": stop.lat, "lon": stop.lon} for stop in stops
                    ],
                    "costing": profile.costing,
                    "format": "osrm",
                    "shape_format": "geojson",
                    "directions_type": "none",
                    "generalize": 0,
                    "costing_options": {profile.costing: profile.options},
                },
                read_refusal=True,
            )
        )
        return payload["routes"][0]

    @classmethod
    def _backup(cls, stops: list[Location], profile: _Profile) -> _Route:
        return cls._backup_get(
            stops, profile, "route", "overview=simplified&geometries=geojson"
        )["routes"][0]

    @classmethod
    def _best_order(cls, stops: list[Location], profile: _Profile) -> list[Location]:
        waypoints = cls._backup_get(
            stops,
            profile,
            "trip",
            "source=first&destination=last&roundtrip=false&overview=false",
        )["waypoints"]
        return [
            stop
            for _, stop in sorted(
                zip(waypoints, stops), key=lambda pair: pair[0]["waypoint_index"]
            )
        ]

    @classmethod
    def _backup_get(
        cls, stops: list[Location], profile: _Profile, service: str, query: str
    ) -> _RouteResponse:
        return cls._read(
            request_open_data(
                "GET",
                f"{cls.BACKUP_URL}/routed-{profile.backup}/{service}"
                f"/v1/driving/{cls._coords(stops)}?{query}",
                read_refusal=True,
            )
        )

    @staticmethod
    def _read(reply: object) -> _RouteResponse:
        payload = cast("_RouteResponse", reply)
        if payload["code"] != "Ok":
            raise MapRequestRefused(payload.get("message", payload["code"]))
        return payload

    @staticmethod
    def _coords(stops: list[Location]) -> str:
        return ";".join(f"{stop.lon},{stop.lat}" for stop in stops)

    @classmethod
    def _build(
        cls,
        route: _Route,
        stops: list[Location],
        order_found: bool,
        speed_kmh: float | None = None,
    ) -> Route:
        legs = [
            cls._leg(leg["distance"], leg["duration"], speed_kmh)
            for leg in route["legs"]
        ]
        totals = cls._leg(
            sum(leg["distance"] for leg in route["legs"]),
            sum(leg["duration"] for leg in route["legs"]),
            speed_kmh,
        )
        return Route(
            distance_m=totals.distance_m,
            minutes=totals.minutes,
            line=route["geometry"],
            legs=legs,
            stops=stops,
            order_found=order_found,
        )

    @staticmethod
    def _leg(distance_m: float, seconds: float, speed_kmh: float | None) -> RouteLeg:
        if speed_kmh is not None:
            seconds = distance_m * 3.6 / speed_kmh
        minutes = round(seconds / 60.0)
        return RouteLeg(
            distance_m=round(distance_m),
            minutes=minutes if distance_m <= 0 or minutes >= 1 else 1,
        )
