from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class Engine:
    """One entry of engines.json: how an engine is called and how its reply is read."""

    name: str
    category: str
    request: str
    reply: str
    items: str
    title: tuple[str, ...]
    url: tuple[str, ...]
    snippet: tuple[str, ...]
    date: tuple[str, ...]
    unwrap: str
    empty: str
    blocked: str
    markup: str
    pause: float
    identify: bool

    @classmethod
    def from_entry(cls, entry: dict[str, object]) -> Engine:
        pause = entry.get("pause", 0)
        return cls(
            name=str(entry["name"]),
            category=str(entry.get("category", "")),
            request=str(entry["request"]),
            reply=str(entry["reply"]),
            items=str(entry["items"]),
            title=_specs(entry["title"]),
            url=_specs(entry["url"]),
            snippet=_specs(entry.get("snippet", [])),
            date=_specs(entry.get("date", [])),
            unwrap=str(entry.get("unwrap", "")),
            empty=str(entry.get("empty", "")),
            blocked=str(entry.get("blocked", "")),
            markup=str(entry.get("markup", "")),
            pause=float(pause) if isinstance(pause, int | float) else 0.0,
            identify=entry.get("identify") is True,
        )


def _specs(value: object) -> tuple[str, ...]:
    if isinstance(value, list):
        return tuple(str(item) for item in value)
    return (str(value),)
