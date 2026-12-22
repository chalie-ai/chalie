from __future__ import annotations

import logging
from typing import ClassVar
from urllib.parse import urlsplit

from services.llm_clients.openai_compatible import OpenAICompatibleClient

logger = logging.getLogger(__name__)


class CerebrasClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'cerebras'
    LABEL: ClassVar[str] = 'Cerebras'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.cerebras.ai/v1'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('limits.max_context_length',)
    WINDOW_FROM_FETCH_MODELS: ClassVar[bool] = True

    SENDS_THINKING_EXTRA_BODY: ClassVar[bool] = False

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        base_url = host or cls.DEFAULT_BASE_URL
        models, error = fetch_openai_compatible_models(base_url, api_key)
        if models is None:
            return None, error
        origin = urlsplit(base_url)
        public_models, public_error = fetch_openai_compatible_models(
            f"{origin.scheme}://{origin.netloc}/public/v1", '', window_fields=cls.WINDOW_FIELDS,
        )
        if public_models is None:
            logger.warning(
                "[%s] public model list unavailable, context windows are unknown: %s",
                cls.__name__, public_error,
            )
        windows = {entry['id']: entry['context_window'] for entry in public_models or []}
        return [{**entry, 'context_window': windows.get(entry['id'])} for entry in models], None
