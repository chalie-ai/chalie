from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class KiloClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'kilo'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'kilo'
    LABEL: ClassVar[str] = 'Kilo Code'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://ai-gateway.kilo.ai/api/v1'
