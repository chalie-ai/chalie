from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class RouteLeg:
    distance_m: int
    minutes: int
