from dataclasses import dataclass, field

from configs.enums.travel_mode import TravelMode
from models.location import Location
from models.route_leg import RouteLeg


@dataclass(frozen=True, slots=True)
class RouteStop:
    """A resolved place and its visit time, kept together when stops move."""

    location: Location
    stop_minutes: int


@dataclass(frozen=True, slots=True)
class Route:
    """The current message's route, including any fixed destination and time limit."""

    stops: list[RouteStop]
    by: TravelMode
    keep_order: bool
    minutes_available: int | None
    fixed_end: bool = False
    distance_m: int = 0
    minutes: int = 0
    line: dict[str, object] | None = None
    legs: list[RouteLeg] = field(default_factory=list)
    order_found: bool = True

    @property
    def total_minutes(self) -> int:
        return self.minutes + sum(stop.stop_minutes for stop in self.stops)
