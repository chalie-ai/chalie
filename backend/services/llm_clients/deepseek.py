from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import DEEPSEEK_REASONING_EFFORTS


class DeepSeekClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'deepseek'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'deepseek'
    LABEL: ClassVar[str] = 'DeepSeek'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.deepseek.com'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = DEEPSEEK_REASONING_EFFORTS
