from dataclasses import dataclass

from models.route_leg import RouteLeg


@dataclass(frozen=True, slots=True)
class Route:
    distance_m: int
    minutes: int
    line: dict[str, object]
    legs: list[RouteLeg]
    order: list[int]
    order_found: bool
