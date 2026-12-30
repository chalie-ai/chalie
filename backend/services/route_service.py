import logging
from typing import ClassVar, NotRequired, TypedDict, cast

import requests

from services.open_data import OPEN_DATA_USER_AGENT

logger = logging.getLogger(__name__)


class _Leg(TypedDict):
    distance: float
    duration: float


class _Route(TypedDict):
    geometry: str
    legs: list[_Leg]


class _RouteResponse(TypedDict):
    code: str
    message: NotRequired[str]
    routes: NotRequired[list[_Route]]


class RouteService:
    """Plans routes between ordered points, preferring Valhalla with OSRM as backup."""

    MAIN_URL: ClassVar[str] = "https://valhalla1.openstreetmap.de/route"
    BACKUP_URL: ClassVar[str] = "https://routing.openstreetmap.de"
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
        try:
            return cls._parse(cls._fetch_main(points, mode))
        except requests.RequestException as exc:
            logger.warning(f"[ROUTE] Valhalla failed for mode '{mode}': {exc}")
        return cls._parse(cls._fetch_backup(points, mode), walk_speed=mode == "walk")

    @classmethod
    def _fetch_main(cls, points: list[tuple[float, float]], mode: str) -> _RouteResponse:
        response = requests.post(
            cls.MAIN_URL,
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
