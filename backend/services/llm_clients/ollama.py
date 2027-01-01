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
from services.llm_clients import media
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.retry_after import retry_after_from_exc
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import OLLAMA_THINK
from exceptions import (
    ContextLimit,
    ProviderResponseError,
    RateLimitError,
    VideoNotAccepted,
)
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)

_MODEL_NAME_RE = re.compile(r"^[A-Za-z0-9._:\-/]+$")
_ALLOWED_HOST_SCHEMES = frozenset({"http", "https"})

_Json: TypeAlias = Union[
    None, bool, int, float, str,
    Sequence["_Json"], Mapping[str, "_Json"],
]


def _validate_model(raw_model: object) -> str:
    if raw_model is None:
        raise ValueError("Ollama config requires a 'model' field")
    text = str(raw_model)
    if not _MODEL_NAME_RE.fullmatch(text):
        raise ValueError(f"Invalid Ollama model identifier: {raw_model!r}")
    return text


def _validate_host(raw_host: object) -> str:
    if raw_host is None:
        raise ValueError("Ollama config requires a 'host' field")
    text = str(raw_host)
    parsed = urlparse(text)
    if parsed.scheme not in _ALLOWED_HOST_SCHEMES or not parsed.netloc:
        raise ValueError(f"Invalid Ollama host URL: {raw_host!r}")
    return text


def _ollama_assistant_message(msg: dict[str, object]) -> dict[str, object]:
    return {
        "role": "assistant",
        "content": msg.get('content', ''),
        "tool_calls": [
            {"function": {"name": cast(dict[str, object], tc)['name'], "arguments": cast(dict[str, object], tc)['input']}}
            for tc in cast(list[object], msg['tool_calls'])
        ],
    }


def _ollama_image_message(msg: dict[str, object], images: list[dict[str, object]]) -> dict[str, object]:
    if any(media.is_video(img) for img in images):
        raise VideoNotAccepted()
    return {
        "role": msg['role'],
        "content": msg.get('content', ''),
        "images": [img['data'] for img in images],
    }


def _ollama_convert_message(msg: dict[str, object]) -> dict[str, object]:
    native = native_message(msg, 'ollama')
    if native is not None:
        return native
    if msg['role'] == 'assistant' and msg.get('tool_calls'):
        return _ollama_assistant_message(msg)
    if msg['role'] == 'tool':
        return {"role": "tool", "content": msg.get('content', '')}
    images = cast(list[dict[str, object]], msg.get('images') or [])
    if images:
        return _ollama_image_message(msg, images)
    return without_native(msg)


def _ollama_convert_messages(messages: list[dict[str, object]]) -> list[dict[str, object]]:
    return [_ollama_convert_message(msg) for msg in messages]


def _parse_chat_response(data: dict[str, object], default_model: str) -> ProviderApiResponse:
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
        stop_reason=cast(Optional[str], data.get('done_reason')),
        thinking_block=thinking_block,
        response_code=200,
        native=msg,
    )


class OllamaClient(ProviderClient):
    CONTENT_FIELD_LABEL: ClassVar[str] = "message.content"

    PLATFORM: ClassVar[str] = 'ollama'
    LABEL: ClassVar[str] = 'Ollama'
    GROUP: ClassVar[str] = 'local'
    DESCRIPTION: ClassVar[str] = 'Runs on your computer'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:11434'
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = ()
    REQUIRES_KEY: ClassVar[bool] = False
    REQUIRES_HOST: ClassVar[bool] = True

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_ollama_models  # noqa: PLC0415
        return fetch_ollama_models(host or cls.DEFAULT_BASE_URL)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.host: str = _validate_host(config.get('host'))
        self.model: str = _validate_model(config.get('model'))
        self._keep_alive: str = cast(str, config.get('keep_alive', '0'))
        self._abort = SocketAbort()

    def abort(self) -> None:
        self._abort.abort()

    def _user_agent(self) -> dict[str, str]:
        from services.llm_service import _app_user_agent  # noqa: PLC0415
        return {"User-Agent": _app_user_agent()}

    def _show(self) -> Optional[dict[str, object]]:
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
        payload = self._show() or {}
        return 'thinking' in cast(list[object], payload.get('capabilities', []))

    def _build_payload(self, system: str, api_messages: list[dict[str, object]], tools: Optional[list[dict[str, object]]],
                       thinking_mode: ThinkingLevel, max_tokens: int | None) -> dict[str, object]:
        payload: dict[str, object] = {
            "model": self.model,
            "messages": [{"role": "system", "content": system}] + api_messages,
            "stream": False,
            "keep_alive": self._keep_alive,
        }
        if max_tokens is not None:
            payload["options"] = {"num_predict": max_tokens}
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
        retry_after = retry_after_from_exc(exc)
        if status == 429:
            raise RateLimitError(str(exc), provider='ollama', retry_after_s=retry_after) from exc
        if status == 413:
            raise ContextLimit(
                f"Ollama rejected payload with HTTP 413 (model={self.model})",
                provider='ollama',
            ) from exc
        raise ProviderResponseError(
            str(exc), response_code=status, provider='ollama', retry_after_s=retry_after,
        ) from exc

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        url = f"{self.host}/api/chat"
        api_messages = _ollama_convert_messages(dto.messages)
        payload = self._build_payload(dto.system, api_messages, dto.tools, dto.thinking_mode, dto.max_tokens)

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
            raise

    def get_context_limit(self) -> int | None:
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
