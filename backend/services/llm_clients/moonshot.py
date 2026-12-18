from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import MOONSHOT_REASONING_EFFORTS


class MoonshotClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'moonshot'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'moonshotai'
    LABEL: ClassVar[str] = 'Moonshot AI (Kimi)'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.moonshot.ai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('context_length',)

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = MOONSHOT_REASONING_EFFORTS
