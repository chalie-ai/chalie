from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class NovitaClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'novita'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'novita-ai'
    LABEL: ClassVar[str] = 'Novita AI'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.novita.ai/openai/v1'

    LOWERS_OUTPUT_CAP_TO_FIT: ClassVar[bool] = True

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('context_size',)
