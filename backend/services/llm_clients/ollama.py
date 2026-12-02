"""
Ollama thin client — wraps the Ollama /api/chat endpoint.

Native size-rejection signal: HTTP 413 → ContextLimit.
This client maps it to ContextLimit instead.

Known quirk (preserved): the `think` flag is gated on model capability
(via /api/show), NOT on ThinkingLevel. ThinkingLevel is effectively ignored
for the on/off decision; only MEDIUM/HIGH/MAX enable the think flag at all,
but whether it actually appears in the payload depends on the model.

Depends on: services.provider_api (contract), services.llm_service
(_app_user_agent).
Consumed by: services.llm_clients.factory (platform dispatch).
"""

from __future__ import annotations

import logging
import re
import time
from typing import ClassVar, Mapping, Optional, Sequence, TypeAlias, Union, cast
from urllib.parse import urlparse
from uuid import uuid4

import httpx
import requests

from configs.enums.thinking_level import ThinkingLevel
from contracts.provider_client import ProviderClient
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import OLLAMA_THINK
from exceptions import (
    ContextLimit,
    ProviderResponseError,
    RateLimitError,
)
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)

# Model identifier accepts alphanumeric, dot, underscore, dash, slash, and the
# `:cloud` / `:7b` size suffix separator. Validating in __init__ acts as a
# CodeQL sanitisation barrier so logging the model name later does not
# trip py/clear-text-logging-sensitive-data on the config-derived value.
_MODEL_NAME_RE = re.compile(r"^[A-Za-z0-9._:\-/]+$")
_ALLOWED_HOST_SCHEMES = frozenset({"http", "https"})

# Recursive JSON value type mirroring requests' ``JsonType`` — the payload a
# ``requests.post(json=...)`` call must carry. Local alias stays portable across
# requests versions (``_types`` arrived only in 2.34, and its aliases exist only
# under TYPE_CHECKING).
_Json: TypeAlias = Union[
    None, bool, int, float, str,
    Sequence["_Json"], Mapping[str, "_Json"],
]


def _validate_model(raw_model: object) -> str:
    """Reject Ollama model identifiers that contain anything but the canonical
    name characters. Raising here acts as a CodeQL sanitisation barrier so
    ``self.model`` is no longer treated as derived-from-config-dict tainted
    data when it later lands in log calls.
    """
    if raw_model is None:
        raise ValueError("Ollama config requires a 'model' field")
    text = str(raw_model)
    if not _MODEL_NAME_RE.fullmatch(text):
        raise ValueError(f"Invalid Ollama model identifier: {raw_model!r}")
    return text


def _validate_host(raw_host: object) -> str:
    """Validate the Ollama host URL via ``urllib.parse.urlparse`` + scheme +
    netloc gates. Same CodeQL-barrier rationale as ``_validate_model``.
    """
    if raw_host is None:
        raise ValueError("Ollama config requires a 'host' field")
    text = str(raw_host)
    parsed = urlparse(text)
    if parsed.scheme not in _ALLOWED_HOST_SCHEMES or not parsed.netloc:
        raise ValueError(f"Invalid Ollama host URL: {raw_host!r}")
    return text


def _ollama_convert_messages(messages: list[dict[str, object]]) -> list[dict[str, object]]:
    """Convert normalised messages to Ollama format (OpenAI-compatible)."""
    result: list[dict[str, object]] = []
    for msg in messages:
        native = native_message(msg, 'ollama')
        if native is not None:
            result.append(native)
        elif msg['role'] == 'assistant' and msg.get('tool_calls'):
            result.append({
                "role": "assistant",
                "content": msg.get('content', ''),
                "tool_calls": [
                    {"function": {"name": cast(dict[str, object], tc)['name'], "arguments": cast(dict[str, object], tc)['input']}}
                    for tc in cast(list[object], msg['tool_calls'])
                ],
            })
        elif msg['role'] == 'tool':
            result.append({"role": "tool", "content": msg.get('content', '')})
        else:
            img = msg.get('image')
            if img:
                result.append({
                    "role": msg['role'],
                    "content": msg.get('content', ''),
                    "images": [cast(dict[str, object], img)['data']],
                })
            else:
                result.append(without_native(msg))
    return result


def _parse_chat_response(data: dict[str, object], default_model: str) -> ProviderApiResponse:
    """Build a ProviderApiResponse from a raw Ollama /api/chat response dict."""
    msg = cast(dict[str, object], data.get('message', {}))
    text = cast(str, msg.get('content', ''))
    thinking_block = cast(str, msg.get('thinking', '')) or None
    tool_calls = None
    raw_tool_calls = msg.get('tool_calls')
    if raw_tool_calls:
        tool_calls = [
            {
                'id': cast(dict[str, object], tc).get('id')
                or f"ollama_{cast(dict[str, object], cast(dict[str, object], tc).get('function', {})).get('name', 'unknown')}_{uuid4().hex[:8]}",
                'name': cast(dict[str, object], cast(dict[str, object], tc).get('function', {})).get('name', ''),
                'input': cast(dict[str, object], cast(dict[str, object], tc).get('function', {})).get('arguments', {}),
            }
            for tc in cast(list[object], raw_tool_calls)
        ]
    # Ollama reports prompt_eval_duration and eval_duration in NANOSECONDS.
    # Defensive read: keys may be absent on older versions or streaming
    # responses; convert to float milliseconds only when present.
    _prompt_duration = data.get('prompt_eval_duration')
    prefill_ms = (_prompt_duration / 1e6) if isinstance(_prompt_duration, (int, float)) else None
    _eval_duration = data.get('eval_duration')
    decode_ms = (_eval_duration / 1e6) if isinstance(_eval_duration, (int, float)) else None
    return ProviderApiResponse(
        text=text,
        model=cast(str, data.get('model', default_model)),
        provider='ollama',
        tokens_input=cast(Optional[int], data.get('prompt_eval_count')),
        tokens_output=cast(Optional[int], data.get('eval_count')),
        prefill_ms=prefill_ms,
        decode_ms=decode_ms,
        tool_calls=tool_calls,
        stop_reason='tool_use' if tool_calls else 'end_turn',
        thinking_block=thinking_block,
        response_code=200,
        native=msg,
    )


class OllamaClient(ProviderClient):
    CONTENT_FIELD_LABEL: ClassVar[str] = "message.content"

    PLATFORM: ClassVar[str] = 'ollama'
    LABEL: ClassVar[str] = 'Ollama (local)'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:11434'
    REQUIRES_KEY: ClassVar[bool] = False
    REQUIRES_HOST: ClassVar[bool] = True

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        """Ollama lists what is pulled locally; it takes no credential."""
        from services.provider_probe import fetch_ollama_models  # noqa: PLC0415
        return fetch_ollama_models(host or cls.DEFAULT_BASE_URL)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.host: str = _validate_host(config.get('host'))
        self.model: str = _validate_model(config.get('model'))
        self._keep_alive: str = cast(str, config.get('keep_alive', '0'))
        self._abort = SocketAbort()

    def abort(self) -> None:
        """End this client's in-flight call from another thread."""
        self._abort.abort()

    def _user_agent(self) -> dict[str, str]:
        from services.llm_service import _app_user_agent  # noqa: PLC0415
        return {"User-Agent": _app_user_agent()}

    def _show(self) -> Optional[dict[str, object]]:
        """POST ``/api/show`` for the configured model, one call per instance.

        The capability and window reads share this response. Returns None —
        never raises — when the host cannot be reached or refuses the model.
        """
        if hasattr(self, '_show_payload'):
            return self._show_payload
        payload: Optional[dict[str, object]] = None
        try:
            resp = requests.post(
                f"{self.host}/api/show",
                json={"name": self.model},
                timeout=5,
                headers=self._user_agent(),
            )
            if resp.ok:
                payload = resp.json()
            else:
                logger.warning(
                    "[OllamaClient] /api/show returned HTTP %s for model=%s",
                    resp.status_code, self.model,
                )
        except Exception as exc:
            logger.warning(
                "[OllamaClient] Could not reach %s for /api/show on model=%s: %s",
                self.host, self.model, exc,
            )
        self._show_payload: Optional[dict[str, object]] = payload
        return payload

    def _model_supports_thinking(self) -> bool:
        """True if the configured model advertises thinking capability; False
        on any error (safe default — the think flag simply won't be sent)."""
        payload = self._show() or {}
        return 'thinking' in cast(list[object], payload.get('capabilities', []))

    def _build_payload(self, system: str, api_messages: list[dict[str, object]], tools: Optional[list[dict[str, object]]],
                       thinking_mode: ThinkingLevel, max_tokens: int) -> dict[str, object]:
        """Build the /api/chat payload dict."""
        payload: dict[str, object] = {
            "model": self.model,
            "messages": [{"role": "system", "content": system}] + api_messages,
            "stream": False,
            "keep_alive": self._keep_alive,
            "options": {"num_predict": max_tokens},
        }
        if tools:
            payload["tools"] = [
                {
                    "type": "function",
                    "function": {
                        "name": t['name'],
                        "description": t.get('description', ''),
                        "parameters": t.get('input_schema', {"type": "object", "properties": {}}),
                    },
                }
                for t in tools
            ]
        # Quirk preserved: think flag is binary and gated on model capability,
        # NOT graduated by level. NONE sends an explicit False — Ollama enables
        # thinking by default on capable models, so omission is not "off".
        think = OLLAMA_THINK.get(thinking_mode)
        if think is not None:
            if self._model_supports_thinking():
                payload["think"] = think
                logger.info(
                    "[THINKING] native flag passed: provider=ollama mode=%s model=%s think=%s",
                    thinking_mode.value, self.model, think,
                )
            else:
                logger.info(
                    "[THINKING] provider=ollama model=%s does not support native think"
                    " — request sent without flag", self.model,
                )
        return payload

    def _handle_http_error(self, exc: httpx.HTTPStatusError) -> None:
        status = exc.response.status_code
        if status == 429:
            raise RateLimitError(str(exc), provider='ollama') from exc
        if status == 413:
            raise ContextLimit(
                f"Ollama rejected payload with HTTP 413 (model={self.model})",
                provider='ollama',
            ) from exc
        raise ProviderResponseError(str(exc), response_code=status, provider='ollama') from exc

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        """Transform DTO → Ollama /api/chat → ProviderApiResponse."""
        url = f"{self.host}/api/chat"
        api_messages = _ollama_convert_messages(dto.messages)
        payload = self._build_payload(dto.system, api_messages, dto.tools, dto.thinking_mode, dto.resolve_max_tokens())

        start = time.time()
        try:
            with httpx.Client(timeout=None, event_hooks=self._abort.hooks()) as http:
                resp = http.post(url, json=cast("_Json", payload), headers=self._user_agent())
            resp.raise_for_status()
            parsed = _parse_chat_response(resp.json(), self.model)
            parsed.latency_ms = int((time.time() - start) * 1000)
            return parsed
        except httpx.TransportError as exc:
            raise ProviderResponseError(str(exc), response_code=0, provider='ollama') from exc
        except httpx.HTTPStatusError as exc:
            self._handle_http_error(exc)
            raise  # pragma: no cover — _handle_http_error always raises

    def get_context_limit(self) -> int | None:
        """Query Ollama for the model's context window size, cached per-instance.

        ``/api/show`` answering is itself the liveness proof, so a host that
        replies without a ``context_length`` in ``model_info`` still yields a
        family-based default rather than nothing — an unmeasured provider raises
        on every turn, which is strictly worse than a conservative window.

        Returns None only when the host cannot be reached or refuses the model:
        a briefly-down Ollama must not stamp a fabricated window onto its row.
        """
        if hasattr(self, '_cached_context_limit'):
            return self._cached_context_limit
        raw_limit: int | None = None
        payload = self._show()
        if payload is not None:
            model_info = cast(dict[str, object], payload.get('model_info', {}))
            for key, val in model_info.items():
                if 'context_length' in key.lower():
                    raw_limit = int(cast(int, val))
                    break
            if raw_limit is None:
                raw_limit = DEFAULT_WINDOW
                logger.info(
                    "[OllamaClient] /api/show reported no context_length for model=%s "
                    "— using DEFAULT_WINDOW=%d",
                    self.model, raw_limit,
                )

        self._cached_context_limit: int | None = raw_limit
        return self._cached_context_limit
