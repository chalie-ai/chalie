
from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import VLLM_REASONING_EFFORTS


class VllmClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'vllm'
    LABEL: ClassVar[str] = 'vLLM (self-hosted)'
    GROUP: ClassVar[str] = 'local'
    DESCRIPTION: ClassVar[str] = 'Your own server'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:8000/v1'
    REQUIRES_KEY: ClassVar[bool] = False

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('max_model_len',)

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = VLLM_REASONING_EFFORTS
