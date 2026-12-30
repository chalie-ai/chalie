import logging
from typing import ClassVar, Literal, NotRequired, TypedDict, cast

import requests

from services.open_data import OPEN_DATA_USER_AGENT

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
    routes: NotRequired[list[_Route]]
    waypoints: NotRequired[list[_Waypoint]]


class RouteService:
    """Plans routes between ordered points, preferring Valhalla with OSRM as backup."""

    MAIN_URL: ClassVar[str] = "https://valhalla1.openstreetmap.de"
    BACKUP_URL: ClassVar[str] = "https://routing.openstreetmap.de"
    MIN_STOPS_TO_REORDER: ClassVar[int] = 4
    MAIN_MAX_STOPS: ClassVar[int] = 10
    WALK_SPEED_KMH: ClassVar[float] = 4.0
    REQUEST_TIMEOUT_SECONDS: ClassVar[int] = 15
    WALK_SNAP_RADIUS_METERS: ClassVar[int] = 25
    _COSTING: ClassVar[dict[str, str]] = {
        "walk": "pedestrian",
        "cycle": "bicycle",
        "drive": "auto",
    }
    MODES: ClassVar[tuple[str, ...]] = tuple(_COSTING)
    _BACKUP_PROFILE: ClassVar[dict[str, str]] = {
        "walk": "foot",
        "cycle": "bike",
        "drive": "car",
    }

    @classmethod
    def route(cls, points: list[tuple[float, float]], mode: str) -> dict[str, object]:
        if len(points) > cls.MAIN_MAX_STOPS:
            return cls._backup_result(points, mode)
        try:
            result = cls._parse(cls._fetch_main(points, mode, "route"))
        except requests.RequestException as exc:
            logger.warning(f"[ROUTE] Valhalla failed for mode '{mode}': {exc}")
            return cls._backup_result(points, mode)
        return result | cls._check_order(points, mode, cast("int", result["minutes"]))

    @classmethod
    def _backup_result(
        cls, points: list[tuple[float, float]], mode: str
    ) -> dict[str, object]:
        backup = cls._parse(cls._fetch_backup(points, mode), walk_speed=mode == "walk")
        return backup | {
            "quicker_order": None,
            "order_checked": len(points) < cls.MIN_STOPS_TO_REORDER,
        }

    @classmethod
    def _check_order(
        cls, points: list[tuple[float, float]], mode: str, minutes: int
    ) -> dict[str, object]:
        if len(points) < cls.MIN_STOPS_TO_REORDER:
            return {"quicker_order": None, "order_checked": True}
        try:
            payload = cls._fetch_main(points, mode, "optimized_route")
            optimized = cls._parse(payload)
            waypoints = payload["waypoints"]
            order = sorted(
                range(len(points)), key=lambda i: waypoints[i]["waypoint_index"]
            )
            if order != list(range(len(points))) and cast("int", optimized["minutes"]) < minutes:
                return {
                    "quicker_order": {
                        "order": order,
                        "distance_m": optimized["distance_m"],
                        "minutes": optimized["minutes"],
                    },
                    "order_checked": True,
                }
            return {"quicker_order": None, "order_checked": True}
        except (requests.RequestException, LookupError, ValueError) as exc:
            logger.warning(f"[ROUTE] order check failed for mode '{mode}': {exc}")
            return {"quicker_order": None, "order_checked": False}

    @classmethod
    def _fetch_main(
        cls,
        points: list[tuple[float, float]],
        mode: str,
        endpoint: Literal["route", "optimized_route"],
    ) -> _RouteResponse:
        response = requests.post(
            f"{cls.MAIN_URL}/{endpoint}",
            json={
                "locations": (
                    [
                        {
                            "lat": lat,
                            "lon": lon,
                            "radius": cls.WALK_SNAP_RADIUS_METERS,
                            "rank_candidates": False,
                        }
                        for lat, lon in points
                    ]
                    if mode == "walk"
                    else [{"lat": lat, "lon": lon} for lat, lon in points]
                ),
                "costing": cls._COSTING[mode],
                "format": "osrm",
                "shape_format": "polyline5",
                "directions_type": "none",
                "generalize": 0,
                "costing_options": (
                    {
                        "pedestrian": {
                            "walking_speed": cls.WALK_SPEED_KMH,
                            "destination_only_penalty": 0,
                            "ignore_oneways": True,
                        }
                    }
                    if mode == "walk"
                    else {}
                ),
            },
            headers={"User-Agent": OPEN_DATA_USER_AGENT},
            timeout=cls.REQUEST_TIMEOUT_SECONDS,
        )
        cls._raise_for_error(response)
        return cast("_RouteResponse", response.json())

    @staticmethod
    def _raise_for_error(response: requests.Response) -> None:
        if response.status_code == 400:
            try:
                body = cast("dict[str, object]", response.json())
            except ValueError:
                body = {}
            if "message" in body:
                raise ValueError(body["message"])
        response.raise_for_status()

    @classmethod
    def _fetch_backup(cls, points: list[tuple[float, float]], mode: str) -> _RouteResponse:
        coords = ";".join(f"{lon},{lat}" for lat, lon in points)
        url = (
            f"{cls.BACKUP_URL}/routed-{cls._BACKUP_PROFILE[mode]}"
            f"/route/v1/driving/{coords}?overview=simplified&geometries=polyline"
        )
        response = requests.get(
            url,
            headers={"User-Agent": OPEN_DATA_USER_AGENT},
            timeout=cls.REQUEST_TIMEOUT_SECONDS,
        )
        cls._raise_for_error(response)
        return cast("_RouteResponse", response.json())

    @classmethod
    def _parse(cls, payload: _RouteResponse, walk_speed: bool = False) -> dict[str, object]:
        if payload["code"] != "Ok":
            raise ValueError(payload.get("message", "routing response code is not Ok"))
        route: _Route = payload["routes"][0]
        legs: list[dict[str, object]] = []
        total_distance_m = 0.0
        total_seconds = 0.0
        for leg in route["legs"]:
            leg_distance_m = float(leg["distance"])
            leg_seconds = float(leg["duration"])
            if walk_speed:
                leg_seconds = leg_distance_m / 1000.0 * 3600.0 / cls.WALK_SPEED_KMH
            leg_minutes = round(leg_seconds / 60.0)
            if leg_distance_m > 0 and leg_minutes < 1:
                leg_minutes = 1
            legs.append(
                {
                    "distance_m": round(leg_distance_m),
                    "minutes": leg_minutes,
                }
            )
            total_distance_m += leg_distance_m
            total_seconds += leg_seconds
        total_minutes = round(total_seconds / 60.0)
        if total_distance_m > 0 and total_minutes < 1:
            total_minutes = 1
        return {
            "distance_m": round(total_distance_m),
            "minutes": total_minutes,
            "line": route["geometry"],
            "legs": legs,
        }
