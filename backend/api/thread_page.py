from __future__ import annotations

from dataclasses import dataclass

from flask import request

from exceptions import EndpointError


def _positive(name: str) -> int | None:
    raw = request.args.get(name)
    if raw is None:
        return None
    if not raw.isdigit() or int(raw) < 1:
        raise EndpointError(f"{name} must be a positive integer")
    return int(raw)


@dataclass(frozen=True)
class ThreadPage:
    """The slice of a thread a read returns: the newest ``limit`` exchanges older than message ``before``."""

    limit: int | None = None
    before: int | None = None

    @classmethod
    def from_query(cls) -> ThreadPage:
        return cls(limit=_positive("limit"), before=_positive("before"))
