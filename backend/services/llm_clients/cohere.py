from __future__ import annotations

from typing import ClassVar
from urllib.parse import urlsplit

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import COHERE_REASONING_EFFORTS

_DEFAULT_LISTING_BASE_URL = 'https://api.cohere.com/v1'


class CohereClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'cohere'
    LABEL: ClassVar[str] = 'Cohere'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.cohere.ai/compatibility/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
    WINDOW_FROM_FETCH_MODELS: ClassVar[bool] = True

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = COHERE_REASONING_EFFORTS

    SENDS_THINKING_EXTRA_BODY: ClassVar[bool] = False

    SENDS_DERIVED_OUTPUT_CAP: ClassVar[bool] = False

    DROPPED_MESSAGE_FIELDS: ClassVar[tuple[str, ...]] = ('reasoning', 'reasoning_content')

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_cohere_models  # noqa: PLC0415
        origin = urlsplit(host or cls.DEFAULT_BASE_URL)
        base_url = (
            _DEFAULT_LISTING_BASE_URL
            if origin.netloc == urlsplit(cls.DEFAULT_BASE_URL).netloc
            else f"{origin.scheme}://{origin.netloc}/v1"
        )
        return fetch_cohere_models(base_url, api_key)
