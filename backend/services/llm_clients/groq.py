from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class GroqClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'groq'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'groq'
    LABEL: ClassVar[str] = 'Groq'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.groq.com/openai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('context_window',)
