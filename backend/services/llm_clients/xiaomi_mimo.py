from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class XiaomiMiMoClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'xiaomi_mimo'
    LABEL: ClassVar[str] = 'Xiaomi MiMo'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.xiaomimimo.com/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
