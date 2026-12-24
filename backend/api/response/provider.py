from __future__ import annotations

from typing import cast

from services.provider_db_service import (
    ProviderDbService,
    effective_image_limit,
    effective_video_limit,
)

from .response import Response


class Provider(Response):
    """Read shape for one provider — api_key is never included."""

    id: int
    name: str
    platform: str
    model: str
    host: str | None
    dimensions: int | None
    timeout: int | None
    supports_vision: bool
    image_limit: int
    video_limit: int
    attach_limit: int
    context_window: int | None

    @classmethod
    def from_row(cls, row: dict[str, object]) -> "Provider":
        return cls(
            id=cast(int, row["id"]),
            name=cast(str, row["name"]),
            platform=cast(str, row["platform"]),
            model=cast(str, row["model"]),
            host=cast("str | None", row.get("host")),
            dimensions=cast("int | None", row.get("dimensions")),
            timeout=cast("int | None", row.get("timeout")),
            supports_vision=bool(row.get("supports_vision")),
            image_limit=effective_image_limit(row),
            video_limit=effective_video_limit(row),
            attach_limit=ProviderDbService().attach_limit(row),
            context_window=cast("int | None", row.get("context_window")),
        )


class ProviderAvailable(Response):
    """Picker-safe view of one provider — the chat picker's fields only, no host, no api_key."""

    id: int
    name: str
    model: str
    attach_limit: int
    context_window: int | None
    image_limit: int
    video_limit: int

    @classmethod
    def from_row(cls, row: dict[str, object]) -> "ProviderAvailable":
        return cls(
            id=cast(int, row["id"]),
            name=cast(str, row["name"]),
            model=cast(str, row["model"]),
            attach_limit=ProviderDbService().attach_limit(row),
            context_window=cast("int | None", row.get("context_window")),
            image_limit=effective_image_limit(row),
            video_limit=effective_video_limit(row),
        )
