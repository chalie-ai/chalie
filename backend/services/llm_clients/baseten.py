from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class BasetenClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'baseten'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'baseten'
    LABEL: ClassVar[str] = 'Baseten'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://inference.baseten.co/v1'

    LOWERS_OUTPUT_CAP_TO_FIT: ClassVar[bool] = True
