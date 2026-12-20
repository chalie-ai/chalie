from __future__ import annotations

from .response import Response


class CatalogRegion(Response):
    """One region a platform serves: the label the wizard shows and the host it fills in."""

    label: str
    host: str


class CatalogEntry(Response):
    """One platform offered by the setup wizard."""

    id: str
    name: str
    platform: str
    group: str
    description: str
    aliases: list[str]
    host: str
    needs_key: bool
    needs_host: bool
    regions: list[CatalogRegion]
