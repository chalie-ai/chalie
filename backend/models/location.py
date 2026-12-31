import math
from dataclasses import dataclass

COORDINATE_DECIMALS = 5
EARTH_RADIUS_M = 6371000.0


@dataclass(frozen=True, slots=True)
class Location:
    name: str
    lat: float
    lon: float
    city: str | None = None

    def distance_m(self, lat: float, lon: float) -> int:
        phi1 = math.radians(self.lat)
        phi2 = math.radians(lat)
        d_lambda = math.radians(lon - self.lon)
        a = (
            math.sin((phi2 - phi1) / 2) ** 2
            + math.cos(phi1) * math.cos(phi2) * math.sin(d_lambda / 2) ** 2
        )
        return round(2 * EARTH_RADIUS_M * math.asin(math.sqrt(a)))
