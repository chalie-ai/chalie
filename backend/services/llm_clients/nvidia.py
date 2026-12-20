from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class NvidiaClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'nvidia'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'nvidia'
    LABEL: ClassVar[str] = 'NVIDIA NIM'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://integrate.api.nvidia.com/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('max_model_len',)
