from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class FireworksClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'fireworks'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'fireworks-ai'
    LABEL: ClassVar[str] = 'Fireworks AI'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.fireworks.ai/inference/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
