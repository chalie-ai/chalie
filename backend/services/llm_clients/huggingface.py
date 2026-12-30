from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class HuggingFaceClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'huggingface'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'huggingface'
    LABEL: ClassVar[str] = 'Hugging Face'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key · many vendors'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://router.huggingface.co/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
