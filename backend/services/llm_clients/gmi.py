from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class GmiClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'gmi'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'gmicloud'
    LABEL: ClassVar[str] = 'GMI Cloud'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.gmi-serving.com/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
