import logging
from typing import ClassVar, NotRequired, TypedDict, cast

import requests

from configs.enums.travel_mode import TravelMode
from models.location import Location
from models.route import Route
from models.route_leg import RouteLeg
from services.open_data import request_open_data

logger = logging.getLogger(__name__)


class _Leg(TypedDict):
    distance: float
    duration: float


class _Route(TypedDict):
    geometry: str
    legs: list[_Leg]


class _Waypoint(TypedDict):
    waypoint_index: int


class _RouteResponse(TypedDict):
    code: str
    message: NotRequired[str]
    routes: list[_Route]
    waypoints: list[_Waypoint]


class RouteService:
    """Plans routes in the best stop order, preferring Valhalla with OSRM as backup."""

    MAIN_URL: ClassVar[str] = "https://valhalla1.openstreetmap.de"
    BACKUP_URL: ClassVar[str] = "https://routing.openstreetmap.de"
    MIN_STOPS_TO_REORDER: ClassVar[int] = 4
    MAIN_MAX_STOPS: ClassVar[int] = 10
    WALK_SPEED_KMH: ClassVar[float] = 4.0
    WALK_SNAP_RADIUS_METERS: ClassVar[int] = 25
    _COSTING: ClassVar[dict[TravelMode, str]] = {
        TravelMode.WALK: "pedestrian",
        TravelMode.CYCLE: "bicycle",
        TravelMode.DRIVE: "auto",
    }
    _COSTING_OPTIONS: ClassVar[dict[TravelMode, dict[str, dict[str, float]]]] = {
        TravelMode.WALK: {
            "pedestrian": {
                "walking_speed": WALK_SPEED_KMH,
                "destination_only_penalty": 0,
                "ignore_oneways": True,
            }
        }
    }
    _STOP_FIELDS: ClassVar[dict[TravelMode, dict[str, float]]] = {
        TravelMode.WALK: {"radius": WALK_SNAP_RADIUS_METERS, "rank_candidates": False},
    }
    _BACKUP_PROFILE: ClassVar[dict[TravelMode, str]] = {
        TravelMode.WALK: "foot",
        TravelMode.CYCLE: "bike",
        TravelMode.DRIVE: "car",
    }

    @classmethod
    def route(cls, stops: list[Location], mode: TravelMode, keep_order: bool) -> Route:
        order = list(range(len(stops)))
        order_found = True
        if not keep_order and len(stops) >= cls.MIN_STOPS_TO_REORDER:
            try:
                order = cls._best_order(stops, mode)
            except (requests.RequestException, LookupError, ValueError) as exc:
                logger.warning(
                    f"[ROUTE] best order failed for mode '{mode.value}': {exc}"
                )
                order_found = False
        ordered = [stops[i] for i in order]
        return cls._build(cls._answer(ordered, mode), order, order_found)

    @classmethod
    def _answer(cls, stops: list[Location], mode: TravelMode) -> _Route:
        if len(stops) <= cls.MAIN_MAX_STOPS:
            try:
                return cls._main(stops, mode)
            except requests.RequestException as exc:
                logger.warning(
                    f"[ROUTE] Valhalla failed for mode '{mode.value}': {exc}"
                )
        return cls._backup(stops, mode)

    @classmethod
    def _main(cls, stops: list[Location], mode: TravelMode) -> _Route:
        payload = cls._read(
            request_open_data(
                "POST",
                f"{cls.MAIN_URL}/route",
                json={
                    "locations": [
                        {"lat": stop.lat, "lon": stop.lon}
                        | cls._STOP_FIELDS.get(mode, {})
                        for stop in stops
                    ],
                    "costing": cls._COSTING[mode],
                    "format": "osrm",
                    "shape_format": "polyline5",
                    "directions_type": "none",
                    "generalize": 0,
                    "costing_options": cls._COSTING_OPTIONS.get(mode, {}),
                },
            )
        )
        return payload["routes"][0]

    @classmethod
    def _backup(cls, stops: list[Location], mode: TravelMode) -> _Route:
        route = cls._backup_get(
            stops, mode, "route", "overview=simplified&geometries=polyline"
        )["routes"][0]
        if mode is TravelMode.WALK:
            for leg in route["legs"]:
                leg["duration"] = leg["distance"] / 1000.0 * 3600.0 / cls.WALK_SPEED_KMH
        return route

    @classmethod
    def _best_order(cls, stops: list[Location], mode: TravelMode) -> list[int]:
        waypoints = cls._backup_get(
            stops,
            mode,
            "trip",
            "source=first&destination=last&roundtrip=false&overview=false",
        )["waypoints"]
        return sorted(range(len(stops)), key=lambda i: waypoints[i]["waypoint_index"])

    @classmethod
    def _backup_get(
        cls, stops: list[Location], mode: TravelMode, service: str, query: str
    ) -> _RouteResponse:
        return cls._read(
            request_open_data(
                "GET",
                f"{cls.BACKUP_URL}/routed-{cls._BACKUP_PROFILE[mode]}/{service}"
                f"/v1/driving/{cls._coords(stops)}?{query}",
            )
        )

    @staticmethod
    def _read(response: requests.Response) -> _RouteResponse:
        if response.status_code != 400:
            response.raise_for_status()
        payload = cast("_RouteResponse", response.json())
        if payload.get("code") != "Ok":
            raise ValueError(payload.get("message", "routing response code is not Ok"))
        return payload

    @staticmethod
    def _coords(stops: list[Location]) -> str:
        return ";".join(f"{stop.lon},{stop.lat}" for stop in stops)

    @classmethod
    def _build(cls, route: _Route, order: list[int], order_found: bool) -> Route:
        legs = [
            cls._leg(float(leg["distance"]), float(leg["duration"]))
            for leg in route["legs"]
        ]
        totals = cls._leg(
            sum(float(leg["distance"]) for leg in route["legs"]),
            sum(float(leg["duration"]) for leg in route["legs"]),
        )
        return Route(
            distance_m=totals.distance_m,
            minutes=totals.minutes,
            line=route["geometry"],
            legs=legs,
            order=order,
            order_found=order_found,
        )

    @staticmethod
    def _leg(distance_m: float, seconds: float) -> RouteLeg:
        minutes = round(seconds / 60.0)
        return RouteLeg(
            distance_m=round(distance_m),
            minutes=minutes if distance_m <= 0 or minutes >= 1 else 1,
        )
