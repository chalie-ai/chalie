from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class ActualClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'actual'
    LABEL: ClassVar[str] = 'Actual'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.actual.inc/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
