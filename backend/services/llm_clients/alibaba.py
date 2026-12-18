from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class AlibabaClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'alibaba'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'alibaba'
    LABEL: ClassVar[str] = 'Alibaba Model Studio (Qwen)'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://dashscope-intl.aliyuncs.com/compatible-mode/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
