from __future__ import annotations

import logging
import re
from dataclasses import replace
from typing import ClassVar, Optional, cast
from urllib.parse import urlparse
from uuid import uuid4

import requests

from configs.enums.thinking_level import ThinkingLevel
from contracts.provider_client import ProviderClient
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import OLLAMA_THINK
from services.llm_transport import PlainTransport, ProviderHttpError, StreamDelta, WireRequest
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)

_MODEL_NAME_RE = re.compile(r"^[A-Za-z0-9._:\-/]+$")
_ALLOWED_HOST_SCHEMES = frozenset({"http", "https"})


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


def _ollama_convert_messages(messages: list[dict[str, object]]) -> list[dict[str, object]]:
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
            images = cast(list[dict[str, object]], msg.get('images') or [])
            if images:
                result.append({
                    "role": msg['role'],
                    "content": msg.get('content', ''),
                    "images": [img['data'] for img in images],
                })
            else:
                result.append(without_native(msg))
    return result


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

    RATE_LIMIT_PROVIDER: ClassVar[str] = 'ollama'

    TRANSPORT: ClassVar[type] = PlainTransport

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        from services.provider_probe import fetch_ollama_models  # noqa: PLC0415
        return fetch_ollama_models(host or cls.DEFAULT_BASE_URL)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.host: str = _validate_host(config.get('host'))
        self.model: str = _validate_model(config.get('model'))
        self._keep_alive: str = cast(str, config.get('keep_alive', '0'))
        self.socket_abort = SocketAbort()

    def abort(self) -> None:
        self.socket_abort.abort()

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
                       thinking_mode: ThinkingLevel, max_tokens: int) -> dict[str, object]:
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

    def wire(self, dto: ProviderApiRequest) -> WireRequest:
        api_messages = _ollama_convert_messages(dto.messages)
        payload = self._build_payload(dto.system, api_messages, dto.tools, dto.thinking_mode, dto.resolve_max_tokens())
        return WireRequest(
            url=f"{self.host}/api/chat",
            headers=self._user_agent(),
            body=payload,
        )

    def streamed(self, wire: WireRequest) -> WireRequest:
        return replace(wire, body={**wire.body, 'stream': True})

    def fold(self, acc: dict[str, object], event: dict[str, object]) -> StreamDelta:
        text = ''
        thinking = ''
        message = event.get('message')
        if isinstance(message, dict):
            target = cast('dict[str, object]', acc.setdefault('message', {'role': 'assistant'}))
            content = message.get('content')
            if isinstance(content, str) and content:
                target['content'] = str(target.get('content') or '') + content
                text = content
            thinking_delta = message.get('thinking')
            if isinstance(thinking_delta, str) and thinking_delta:
                target['thinking'] = str(target.get('thinking') or '') + thinking_delta
                thinking = thinking_delta
            tool_calls = message.get('tool_calls')
            if isinstance(tool_calls, list) and tool_calls:
                cast('list[object]', target.setdefault('tool_calls', [])).extend(tool_calls)
        for key, value in event.items():
            if key != 'message' and value is not None:
                acc[key] = value
        return StreamDelta(text=text, thinking=thinking)

    def parse(self, payload: dict[str, object], latency_ms: int) -> ProviderApiResponse:
        parsed = _parse_chat_response(payload, self.model)
        parsed.latency_ms = latency_ms
        return parsed

    def degrade(self, wire: WireRequest, err: ProviderHttpError) -> WireRequest | None:
        return None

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
