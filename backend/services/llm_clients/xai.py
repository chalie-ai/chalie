from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_responses import OpenAIResponsesClient
from services.llm_clients.thinking_map import XAI_REASONING_EFFORTS


class XaiClient(OpenAIResponsesClient):
    PLATFORM: ClassVar[str] = 'xai'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'xai'
    LABEL: ClassVar[str] = 'xAI (Grok)'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('grok',)
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.x.ai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('context_length',)

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = XAI_REASONING_EFFORTS
