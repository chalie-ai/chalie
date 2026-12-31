from typing import NotRequired, TypedDict


class Place(TypedDict):
    name: str
    about: NotRequired[str]
    address: NotRequired[str]
    lat: NotRequired[float]
    lon: NotRequired[float]
    distance_m: NotRequired[int]
    hours: NotRequired[str]
    phone: NotRequired[str]
    website: NotRequired[str]
