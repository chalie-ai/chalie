from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class NebiusClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'nebius'
    LABEL: ClassVar[str] = 'Nebius Token Factory'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.tokenfactory.nebius.com/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
