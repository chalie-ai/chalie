from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class UpstageClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'upstage'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'upstage'
    LABEL: ClassVar[str] = 'Upstage Solar'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.upstage.ai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
