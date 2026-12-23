from __future__ import annotations

from typing import ClassVar
from urllib.parse import urlsplit

from services.llm_clients.openai_compatible import OpenAICompatibleClient


class ArceeClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'arcee'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'arcee'
    LABEL: ClassVar[str] = 'Arcee AI'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.arcee.ai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        origin = urlsplit(host or cls.DEFAULT_BASE_URL)
        return fetch_openai_compatible_models(
            f"{origin.scheme}://{origin.netloc}/api/v1", api_key,
            window_fields=cls.WINDOW_FIELDS,
        )
