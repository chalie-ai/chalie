from __future__ import annotations

from .response import Response


class ModelInfo(Response):
    """One model entry returned by the list-models action."""

    id: str
    display_name: str | None = None
    context_window: int | None = None


class ListModelsResult(Response):
    """Result of listing a platform's available models — success and upstream-failure both."""

    models: list[ModelInfo]
    error: str | None = None