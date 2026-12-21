from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class NousClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'nous'
    LABEL: ClassVar[str] = 'Nous Portal'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://inference-api.nousresearch.com/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
