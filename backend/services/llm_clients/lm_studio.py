from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class LmStudioClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'lm_studio'
    LABEL: ClassVar[str] = 'LM Studio (local)'
    GROUP: ClassVar[str] = 'local'
    DESCRIPTION: ClassVar[str] = 'Runs on your computer'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:1234/v1'
    REQUIRES_KEY: ClassVar[bool] = False
