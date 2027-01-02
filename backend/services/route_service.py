import logging
import math
from dataclasses import replace
from decimal import Decimal
from typing import ClassVar, NamedTuple, NotRequired, TypedDict, cast

import requests

from configs.enums.travel_mode import TravelMode
from exceptions import MapRequestRefused
from models.route import Route, RouteStop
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
    def route(cls, plan: Route) -> Route:
        if len(plan.stops) == 1:
            return plan
        if len(plan.stops) == 2 and plan.stops[0].location.distance_m(plan.stops[1].location) == 0:
            return replace(plan, legs=[RouteLeg(0, 0)])
        profile = cls._PROFILES[plan.by]
        if not plan.keep_order and len(plan.stops) >= cls.MIN_STOPS_TO_REORDER:
            try:
                plan = replace(plan, stops=cls._best_order(plan.stops, profile))
            except (requests.RequestException, MapRequestRefused) as exc:
                logger.warning(f"[ROUTE] best order failed for mode '{plan.by.value}': {exc}")
                plan = replace(plan, order_found=False)
        if len(plan.stops) <= cls.MAIN_MAX_STOPS:
            try:
                return cls._build(cls._main(plan.stops, profile), plan)
            except requests.RequestException as exc:
                logger.warning(f"[ROUTE] Valhalla failed for mode '{plan.by.value}': {exc}")
        return cls._build(cls._backup(plan.stops, profile), plan, profile.backup_speed_kmh)

    @classmethod
    def _main(cls, stops: list[RouteStop], profile: _Profile) -> _Route:
        payload = cls._read(
            request_open_data(
                "POST",
                f"{cls.MAIN_URL}/route",
                json={
                    "locations": [
                        {"lat": stop.location.lat, "lon": stop.location.lon} for stop in stops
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
    def _backup(cls, stops: list[RouteStop], profile: _Profile) -> _Route:
        return cls._backup_get(
            stops, profile, "route", "overview=simplified&geometries=geojson"
        )["routes"][0]

    @classmethod
    def _best_order(cls, stops: list[RouteStop], profile: _Profile) -> list[RouteStop]:
        waypoints = cls._backup_get(
            stops,
            profile,
            "trip",
            "source=first&destination=last&roundtrip=false&overview=false",
        )["waypoints"]
        order = [waypoint["waypoint_index"] for waypoint in waypoints]
        if sorted(order) != list(range(len(stops))) or order[0] != 0 or order[-1] != len(stops) - 1:
            raise MapRequestRefused("The suggested order changed the stops or endpoints.")
        return [stop for _, stop in sorted(zip(order, stops), key=lambda pair: pair[0])]

    @classmethod
    def _backup_get(
        cls, stops: list[RouteStop], profile: _Profile, service: str, query: str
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
    def _coords(stops: list[RouteStop]) -> str:
        return ";".join(f"{stop.location.lon},{stop.location.lat}" for stop in stops)

    @staticmethod
    def _build(route: _Route, plan: Route, speed_kmh: float | None = None) -> Route:
        if len(route["legs"]) != len(plan.stops) - 1:
            raise MapRequestRefused("The route does not connect every stop.")
        legs = []
        distance = seconds = Decimal(0)
        minutes = 0
        for leg in route["legs"]:
            distance += Decimal(str(leg["distance"]))
            seconds += Decimal(str(leg["duration"]))
            elapsed = seconds if speed_kmh is None else distance * Decimal("3.6") / Decimal(str(speed_kmh))
            rounded = math.ceil(elapsed / 60)
            legs.append(RouteLeg(round(leg["distance"]), rounded - minutes))
            minutes = rounded
        return replace(plan, distance_m=round(distance), minutes=minutes, line=route["geometry"], legs=legs)
