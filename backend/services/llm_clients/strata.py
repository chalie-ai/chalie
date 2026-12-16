from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import STRATA_REASONING_EFFORTS


class StrataClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'strata'
    LABEL: ClassVar[str] = 'Strata (self-hosted)'
    GROUP: ClassVar[str] = 'local'
    DESCRIPTION: ClassVar[str] = 'Your own server'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:8080/v1'
    REQUIRES_KEY: ClassVar[bool] = False

    NO_CACHE_BODY: ClassVar[dict[str, object]] = {'strata_checkpoint': False}

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('max_model_len',)

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = STRATA_REASONING_EFFORTS
