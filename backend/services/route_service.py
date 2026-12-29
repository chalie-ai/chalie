import logging
from typing import ClassVar

import requests

logger = logging.getLogger(__name__)


class RouteService:
    """Plans routes between ordered points, preferring Valhalla with OSRM as backup."""

    MAIN_URL: ClassVar[str] = "https://valhalla1.openstreetmap.de/route"
    BACKUP_URL: ClassVar[str] = "https://routing.openstreetmap.de"
    WALK_SPEED_KMH: ClassVar[float] = 4.0
    REQUEST_TIMEOUT_SECONDS: ClassVar[int] = 15
    WALK_SNAP_RADIUS_METERS: ClassVar[int] = 25
    USER_AGENT: ClassVar[str] = "Chalie/1.0 (+https://chalie.ai)"
    _COSTING: ClassVar[dict[str, str]] = {
        "walk": "pedestrian",
        "cycle": "bicycle",
        "drive": "auto",
    }
    _BACKUP_PROFILE: ClassVar[dict[str, str]] = {
        "walk": "foot",
        "cycle": "bike",
        "drive": "car",
    }

    @classmethod
    def route(cls, points: list[tuple[float, float]], mode: str) -> dict[str, object]:
        if mode not in cls._COSTING:
            raise ValueError(f"unsupported routing mode: {mode!r}")
        try:
            return cls._parse(cls._fetch_main(points, mode))
        except requests.RequestException as exc:
            logger.warning(f"[ROUTE] Valhalla failed for mode '{mode}': {exc}")
        return cls._parse(cls._fetch_backup(points, mode), walk_speed=mode == "walk")

    @classmethod
    def _fetch_main(cls, points: list[tuple[float, float]], mode: str) -> dict[str, object]:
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
            headers={"User-Agent": cls.USER_AGENT},
            timeout=cls.REQUEST_TIMEOUT_SECONDS,
        )
        cls._raise_for_error(response)
        payload: dict[str, object] = response.json()
        return payload

    @staticmethod
    def _raise_for_error(response: requests.Response) -> None:
        if response.status_code == 400:
            try:
                body = response.json()
            except ValueError:
                body = None
            if isinstance(body, dict):
                message = body.get("message")
                if isinstance(message, str):
                    raise ValueError(message)
        response.raise_for_status()

    @classmethod
    def _fetch_backup(cls, points: list[tuple[float, float]], mode: str) -> dict[str, object]:
        coords = ";".join(f"{lon},{lat}" for lat, lon in points)
        url = (
            f"{cls.BACKUP_URL}/routed-{cls._BACKUP_PROFILE[mode]}"
            f"/route/v1/driving/{coords}?overview=simplified&geometries=polyline"
        )
        response = requests.get(
            url,
            headers={"User-Agent": cls.USER_AGENT},
            timeout=cls.REQUEST_TIMEOUT_SECONDS,
        )
        cls._raise_for_error(response)
        payload: dict[str, object] = response.json()
        return payload

    @classmethod
    def _parse(cls, payload: dict[str, object], walk_speed: bool = False) -> dict[str, object]:
        if payload.get("code") != "Ok":
            raise ValueError(str(payload.get("message", "routing response code is not Ok")))
        routes = payload.get("routes")
        if not isinstance(routes, list) or not routes or not isinstance(routes[0], dict):
            raise ValueError("routing response contains no usable route")
        route: dict[str, object] = routes[0]
        line = route.get("geometry")
        if not isinstance(line, str):
            raise ValueError("routing response route has no geometry")
        raw_legs = route.get("legs")
        if not isinstance(raw_legs, list) or not raw_legs:
            raise ValueError("routing response route has no legs")
        legs: list[dict[str, object]] = []
        total_distance_m = 0.0
        total_seconds = 0.0
        for raw_leg in raw_legs:
            if not isinstance(raw_leg, dict):
                raise ValueError("routing response leg is not an object")
            distance = raw_leg.get("distance")
            seconds = raw_leg.get("duration")
            if not isinstance(distance, (int, float)) or not isinstance(seconds, (int, float)):
                raise ValueError("routing response leg lacks distance or duration")
            leg_distance_m = float(distance)
            leg_seconds = float(seconds)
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
            "line": line,
            "legs": legs,
        }
