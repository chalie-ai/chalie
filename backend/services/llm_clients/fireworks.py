from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class FireworksClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'fireworks'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'fireworks-ai'
    LABEL: ClassVar[str] = 'Fireworks AI'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.fireworks.ai/inference/v1'

    LOWERS_OUTPUT_CAP_TO_FIT: ClassVar[bool] = True

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
