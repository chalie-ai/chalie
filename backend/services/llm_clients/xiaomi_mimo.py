from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class XiaomiMiMoClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'xiaomi_mimo'
    LABEL: ClassVar[str] = 'Xiaomi MiMo'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.xiaomimimo.com/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
