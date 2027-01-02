from enum import Enum


class TravelMode(str, Enum):
    WALK = "walk"
    CYCLE = "cycle"
    DRIVE = "drive"
