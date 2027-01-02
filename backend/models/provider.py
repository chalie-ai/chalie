from __future__ import annotations

from typing import ClassVar

from models.model import Model


class Provider(Model):
    """One ``providers`` row, keyed by the plain autoincrement ``id``."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id",
        "name",
        "platform",
        "model",
        "host",
        "api_key",
        "dimensions",
        "timeout",
        "supports_vision",
        "image_limit",
        "video_limit",
        "context_window",
        "created_at",
        "updated_at",
    )

    name: str
    platform: str
    model: str
    host: str | None
    api_key: str | None
    dimensions: int | None
    timeout: int
    supports_vision: int
    image_limit: int | None
    video_limit: int | None
    context_window: int | None
    created_at: str
    updated_at: str

    @classmethod
    def get_table(cls) -> str:
        return "providers"

    @classmethod
    def list_summaries(cls) -> list[dict[str, object]]:
        cursor = cls._bound_connection().execute(
            "SELECT id, name, platform, model, host, "
            "(api_key IS NOT NULL) AS has_api_key, "
            "dimensions, timeout, supports_vision, image_limit, video_limit, context_window "
            "FROM providers ORDER BY name"
        )
        return [dict(row) for row in cursor.fetchall()]

    @classmethod
    def touch(cls, provider_id: int) -> None:
        cls._bound_connection().execute(
            "UPDATE providers SET updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            (provider_id,),
        )
