from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class OpenRouterClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'openrouter'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'openrouter'
    LABEL: ClassVar[str] = 'OpenRouter'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key · many vendors'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://openrouter.ai/api/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = (
        'top_provider.context_length',
        'context_length',
    )
