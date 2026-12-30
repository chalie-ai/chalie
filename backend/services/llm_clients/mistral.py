from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import MISTRAL_REASONING_EFFORTS


class MistralClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'mistral'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'mistral'
    LABEL: ClassVar[str] = 'Mistral'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.mistral.ai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('max_context_length',)

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = MISTRAL_REASONING_EFFORTS
