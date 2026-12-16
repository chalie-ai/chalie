from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class CommandCodeClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'commandcode'
    LABEL: ClassVar[str] = 'CommandCode'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.commandcode.ai/provider/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
