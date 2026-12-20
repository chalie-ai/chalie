from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class OllamaCloudClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'ollama_cloud'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'ollama-cloud'
    LABEL: ClassVar[str] = 'Ollama Cloud'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://ollama.com/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
