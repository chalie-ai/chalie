from __future__ import annotations

from typing import ClassVar
from urllib.parse import urlsplit

import requests as req

from services.llm_clients.openai_compatible import OpenAICompatibleClient

_LIST_MODELS_TIMEOUT = 8


def _native_models_url(base: str) -> str:
    text = (base or '').strip()
    if '://' not in text:
        text = 'http://' + text
    origin = urlsplit(text)
    return f"{origin.scheme}://{origin.netloc}/api/v1/models"


def _positive_int(value: object) -> int | None:
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value if value > 0 else None


def _entry_window(entry: dict[str, object]) -> int | None:
    instances = entry.get('loaded_instances')
    if isinstance(instances, list) and instances and isinstance(instances[0], dict):
        config = instances[0].get('config')
        if isinstance(config, dict):
            loaded = _positive_int(config.get('context_length'))
            if loaded is not None:
                return loaded
    return _positive_int(entry.get('max_context_length'))


def _native_entries(base: str) -> list[dict[str, object]]:
    response = req.get(_native_models_url(base), timeout=_LIST_MODELS_TIMEOUT)
    response.raise_for_status()
    data: object = response.json()
    items: object = data
    if isinstance(data, dict):
        items = data.get('models')
        if items is None:
            items = data.get('data')
    entries: list[dict[str, object]] = []
    if isinstance(items, list):
        for item in items:
            if isinstance(item, dict):
                entries.append(item)
    return entries


class LmStudioClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'lm_studio'
    LABEL: ClassVar[str] = 'LM Studio (local)'
    GROUP: ClassVar[str] = 'local'
    DESCRIPTION: ClassVar[str] = 'Runs on your computer'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:1234/v1'
    REQUIRES_KEY: ClassVar[bool] = False

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        base = host or cls.DEFAULT_BASE_URL
        try:
            entries = _native_entries(base)
        except Exception:
            return fetch_openai_compatible_models(base, api_key)
        models: list[dict[str, str | None]] = []
        for entry in entries:
            mid = entry.get('id')
            if not isinstance(mid, str) or not mid:
                continue
            window = _entry_window(entry)
            models.append({
                'id': mid,
                'display_name': None,
                'context_window': str(window) if window is not None else None,
            })
        return models, None

    def _window_from_models_endpoint(self) -> int | None:
        host = self._config.get('host')
        base = host if isinstance(host, str) and host else self.DEFAULT_BASE_URL
        try:
            entries = _native_entries(base)
        except Exception:
            return None
        slug = self.model.strip().lower()
        for entry in entries:
            mid = entry.get('id')
            if isinstance(mid, str) and mid.strip().lower() == slug:
                return _entry_window(entry)
        return None
