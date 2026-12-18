from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class NovitaClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'novita'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'novita-ai'
    LABEL: ClassVar[str] = 'Novita AI'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.novita.ai/openai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('context_size',)
