from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import COMMANDCODE_REASONING_EFFORTS


class CommandCodeClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'commandcode'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'commandcode'
    LABEL: ClassVar[str] = 'CommandCode'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.commandcode.ai/provider/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = COMMANDCODE_REASONING_EFFORTS

    SENDS_THINKING_EXTRA_BODY: ClassVar[bool] = False
