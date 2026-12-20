from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class DeepInfraClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'deepinfra'
    LABEL: ClassVar[str] = 'DeepInfra'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.deepinfra.com/v1/openai'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
