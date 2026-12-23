from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import TOGETHER_REASONING_EFFORTS


def _chat_entry(entry: dict[str, object]) -> bool:
    return entry.get('type') not in (
        'image', 'embedding', 'moderation', 'rerank', 'audio', 'transcribe', 'video',
    )


class TogetherClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'together'
    LABEL: ClassVar[str] = 'Together AI'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.together.ai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('context_length',)
    WINDOW_FROM_FETCH_MODELS: ClassVar[bool] = True

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = TOGETHER_REASONING_EFFORTS

    SENDS_THINKING_EXTRA_BODY: ClassVar[bool] = False

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        return fetch_openai_compatible_models(
            host or cls.DEFAULT_BASE_URL, api_key, keep=_chat_entry,
            window_fields=cls.WINDOW_FIELDS,
        )
