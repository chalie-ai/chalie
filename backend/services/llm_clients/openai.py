from __future__ import annotations

import logging
import re
from typing import TYPE_CHECKING, Callable, ClassVar, cast

if TYPE_CHECKING:
    import openai as _openai_mod

from services.llm_clients.openai_responses import OpenAIResponsesClient

logger = logging.getLogger(__name__)

_OPENAI_PUBLISHED_WINDOWS: tuple[tuple[str, int], ...] = (
    ('gpt-3.5-turbo', 16_385),
    ('gpt-4-turbo', 128_000),
    ('gpt-4.1', 1_047_576),
    ('gpt-4o', 128_000),
    ('gpt-4', 8_192),
    ('gpt-5', 400_000),
    ('o1', 200_000),
    ('o3', 200_000),
    ('o4', 200_000),
)

_CONTEXT_LIMIT_RE = re.compile(
    r"maximum context length is\s+([\d,_]+)\s*tokens", re.I,
)

_OVERFLOW_TOKENS = 1_000_000_000


def _window_from_error_message(message: str) -> int | None:
    match = _CONTEXT_LIMIT_RE.search(message or "")
    if match is None:
        return None
    text = match.group(1).replace(",", "").replace("_", "")
    try:
        value = int(text)
        return value if value > 0 else None
    except ValueError:
        return None


def _extract_window_from_error(exc: object) -> int | None:
    window = _window_from_error_message(str(exc))
    if window is not None:
        return window
    body = getattr(exc, 'body', None)
    error = body.get('error') if isinstance(body, dict) else None
    message = error.get('message') if isinstance(error, dict) else None
    return _window_from_error_message(message) if isinstance(message, str) else None


def _published_openai_window(model: str) -> int | None:
    slug = (model or '').lower()
    for prefix, window in sorted(
        _OPENAI_PUBLISHED_WINDOWS, key=lambda pair: len(pair[0]), reverse=True,
    ):
        if slug.startswith(prefix):
            return window
    return None


class OpenAIClient(OpenAIResponsesClient):
    """api.openai.com — the SDK's own default base URL."""

    PLATFORM: ClassVar[str] = 'openai'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'openai'
    LABEL: ClassVar[str] = 'OpenAI'
    GROUP: ClassVar[str] = 'frontier'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = ''
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = False

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_models  # noqa: PLC0415
        return fetch_openai_models(api_key)

    def _probe_context_window(self) -> int | None:
        window = _published_openai_window(self.model)
        if window is None:
            window = self._probe_via_overflow()
        if window is None:
            window = self._probe_via_ping()
        return window

    def _probe_via_overflow(self) -> int | None:
        if self._config.get('host'):
            return None

        import openai as openai_mod  # noqa: PLC0415
        try:
            with self._get_client() as client:
                create = cast(
                    "Callable[..., _openai_mod.types.chat.ChatCompletion]",
                    client.chat.completions.create,
                )
                try:
                    create(
                        model=self.model,
                        messages=[{"role": "user", "content": "."}],
                        max_completion_tokens=_OVERFLOW_TOKENS,
                    )
                except openai_mod.APIStatusError as first_err:
                    extracted = _extract_window_from_error(first_err)
                    if extracted is not None:
                        return extracted
                    try:
                        create(
                            model=self.model,
                            messages=[{"role": "user", "content": "."}],
                            max_tokens=_OVERFLOW_TOKENS,
                        )
                    except openai_mod.APIStatusError as second_err:
                        return _extract_window_from_error(second_err)
        except Exception as exc:
            logger.warning(
                "[%s] Overflow probe failed for model=%s: %s",
                type(self).__name__, self.model, exc,
            )
            return None

        return None
