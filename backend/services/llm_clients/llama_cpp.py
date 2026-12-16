
from __future__ import annotations

import logging
from typing import ClassVar, cast
from urllib.parse import urlsplit, urlunsplit

import httpx

from services.llm_clients.openai_compatible import OpenAICompatibleClient, _positive_int

logger = logging.getLogger(__name__)


class LlamaCppClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'llama_cpp'
    LABEL: ClassVar[str] = 'llama.cpp (self-hosted)'
    GROUP: ClassVar[str] = 'local'
    DESCRIPTION: ClassVar[str] = 'Your own server'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:8080/v1'
    REQUIRES_KEY: ClassVar[bool] = False

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('meta.n_ctx',)

    def _probe_context_window(self) -> int | None:
        window = self._window_from_models_endpoint()
        if window is None:
            window = self._window_from_props()
        return window if window is not None else self._probe_via_ping()

    def _window_from_props(self) -> int | None:
        url = self._props_url()
        if url is None:
            return None

        headers = {}
        api_key = self._config.get('api_key')
        if api_key:
            headers['Authorization'] = f'Bearer {api_key}'

        try:
            with httpx.Client(timeout=None, event_hooks=self._abort.hooks()) as http:
                resp = http.get(url, headers=headers)
            resp.raise_for_status()
            payload = cast(dict[str, object], resp.json())
        except Exception as exc:
            logger.warning(
                "[LlamaCppClient] /props unavailable for window detection on model=%s: %s",
                self.model, exc,
            )
            return None

        settings = payload.get('default_generation_settings')
        if not isinstance(settings, dict):
            return None
        return _positive_int(cast(dict[str, object], settings).get('n_ctx'))

    def _props_url(self) -> str | None:
        host = cast(str, self._config.get('host') or '')
        if not host:
            return None
        parts = urlsplit(host)
        path = parts.path.rstrip('/')
        if path.endswith('/v1'):
            path = path[: -len('/v1')]
        return urlunsplit((parts.scheme, parts.netloc, f'{path}/props', '', ''))
