from dataclasses import dataclass

from models.place import Place


@dataclass(frozen=True, slots=True)
class FoundPlaces:
    """Places near a location, and whether their details failed to load."""

    places: list[Place]
    details_failed: bool = False
