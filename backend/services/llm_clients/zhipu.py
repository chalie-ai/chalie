from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import ZHIPU_REASONING_EFFORTS


class ZhipuClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'zhipu'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'zhipuai'
    LABEL: ClassVar[str] = 'Zhipu AI (GLM)'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('glm', 'china')
    DEFAULT_BASE_URL: ClassVar[str] = 'https://open.bigmodel.cn/api/paas/v4'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = ZHIPU_REASONING_EFFORTS
