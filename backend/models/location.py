import math
from dataclasses import dataclass

from models.place import Place

COORDINATE_DECIMALS = 5
EARTH_RADIUS_M = 6371000.0


@dataclass(frozen=True, slots=True)
class Location:
    name: str
    lat: float
    lon: float
    city: str | None = None
    address: str | None = None
    category: str | None = None
    type: str | None = None
    operator: str | None = None
    station: str | None = None

    def __post_init__(self) -> None:
        object.__setattr__(self, "lat", round(self.lat, COORDINATE_DECIMALS))
        object.__setattr__(self, "lon", round(self.lon, COORDINATE_DECIMALS))

    def distance_m(self, other: "Location") -> int:
        phi1 = math.radians(self.lat)
        phi2 = math.radians(other.lat)
        d_lambda = math.radians(other.lon - self.lon)
        a = (
            math.sin((phi2 - phi1) / 2) ** 2
            + math.cos(phi1) * math.cos(phi2) * math.sin(d_lambda / 2) ** 2
        )
        return round(2 * EARTH_RADIUS_M * math.asin(math.sqrt(a)))

    def as_place(self, centre: "Location") -> Place:
        return {
            "name": self.name,
            "lat": self.lat,
            "lon": self.lon,
            "distance_m": centre.distance_m(self),
        }
