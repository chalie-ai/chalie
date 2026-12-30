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
    """Plans routes in the best stop order, preferring Valhalla with OSRM as backup."""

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
    def route(
        cls, points: list[tuple[float, float]], mode: str, keep_order: bool
    ) -> dict[str, object]:
        order = list(range(len(points)))
        order_found = True
        if not keep_order and len(points) >= cls.MIN_STOPS_TO_REORDER:
            try:
                order = cls._best_order(points, mode)
            except (requests.RequestException, LookupError, ValueError) as exc:
                logger.warning(f"[ROUTE] best order failed for mode '{mode}': {exc}")
                order_found = False
        ordered = [points[i] for i in order]
        result: dict[str, object]
        if len(ordered) > cls.MAIN_MAX_STOPS:
            result = cls._backup_result(ordered, mode)
        else:
            try:
                result = cls._parse(cls._fetch_main(ordered, mode))
            except requests.RequestException as exc:
                logger.warning(f"[ROUTE] Valhalla failed for mode '{mode}': {exc}")
                result = cls._backup_result(ordered, mode)
        return result | {"order": order, "order_found": order_found}

    @classmethod
    def _backup_result(
        cls, points: list[tuple[float, float]], mode: str
    ) -> dict[str, object]:
        return cls._parse(
            cls._get_backup(
                points, mode, "route", "overview=simplified&geometries=polyline"
            ),
            walk_speed=mode == "walk",
        )

    @classmethod
    def _best_order(
        cls, points: list[tuple[float, float]], mode: str
    ) -> list[int]:
        payload = cls._get_backup(
            points,
            mode,
            "trip",
            "source=first&destination=last&roundtrip=false&overview=false",
        )
        if payload["code"] != "Ok":
            raise ValueError(payload.get("message", "routing response code is not Ok"))
        waypoints = payload["waypoints"]
        return sorted(range(len(points)), key=lambda i: waypoints[i]["waypoint_index"])

    @classmethod
    def _fetch_main(
        cls,
        points: list[tuple[float, float]],
        mode: str,
    ) -> _RouteResponse:
        response = requests.post(
            f"{cls.MAIN_URL}/route",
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
    def _get_backup(
        cls,
        points: list[tuple[float, float]],
        mode: str,
        service: Literal["route", "trip"],
        query: str,
    ) -> _RouteResponse:
        coords = ";".join(f"{lon},{lat}" for lat, lon in points)
        response = requests.get(
            f"{cls.BACKUP_URL}/routed-{cls._BACKUP_PROFILE[mode]}"
            f"/{service}/v1/driving/{coords}?{query}",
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
