from __future__ import annotations

import json
import logging
from dataclasses import replace
from typing import TYPE_CHECKING, Callable, ClassVar, Optional, Sequence, TypeAlias, cast

if TYPE_CHECKING:
    from typing import Protocol

    import openai as _openai_mod

    _Msg = dict[str, object]

    class _ToolFunction(Protocol):
        arguments: "str | None"
        name: str

    class _ToolCall(Protocol):
        id: str
        type: str
        function: _ToolFunction

    class _ChatMessage(Protocol):
        content: "str | None"
        tool_calls: "list[_ToolCall] | None"

from configs.enums.thinking_level import ThinkingLevel
from contracts.provider_client import ProviderClient
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import (
    OPENAI_COMPATIBLE_NONE_BODY,
    OPENAI_NONE_FALLBACK_EFFORT,
    OPENAI_REASONING_EFFORTS,
)
from services.llm_log_service import LlmLogService
from services.llm_transport import PlainTransport, ProviderHttpError, StreamDelta, WireRequest
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)

_APP_URL = "https://chalie.ai"
_APP_TITLE = "Chalie"

_UNAUTHENTICATED_PLACEHOLDER_KEY = "EMPTY"

_COMPLETION_USAGE: TypeAlias = "_openai_mod.types.CompletionUsage"

def _as_dict(entry: object) -> dict[str, object]:
    if isinstance(entry, dict):
        return dict(entry)
    data: dict[str, object] = {}
    dump = getattr(entry, 'model_dump', None)
    if callable(dump):
        try:
            dumped = dump()
        except Exception:  # noqa: BLE001 - a vendor extra must never break a probe
            dumped = None
        if isinstance(dumped, dict):
            data.update(dumped)
    extra = getattr(entry, 'model_extra', None)
    if isinstance(extra, dict):
        data.update(extra)
    return data


def _positive_int(value: object) -> int | None:
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value if value > 0 else None


def _resolve_path(data: dict[str, object], path: str) -> object | None:
    current: object = data
    for key in path.split('.'):
        if not isinstance(current, dict):
            return None
        current = cast(dict[str, object], current).get(key)
    return current


def _select_models_entry(entries: "Sequence[object]", target: str) -> object | None:
    slug = (target or '').strip().lower()
    for entry in entries:
        data = _as_dict(entry)
        for field in ('id', 'root'):
            value = data.get(field)
            if isinstance(value, str) and value.strip().lower() == slug:
                return entry
    return entries[0] if len(entries) == 1 else None


def _openai_convert_messages(messages: "list[_Msg]") -> "list[_Msg]":
    result: "list[_Msg]" = []
    for msg in messages:
        native = native_message(msg, 'openai')
        if native is not None:
            result.append(native)
        elif msg['role'] == 'assistant' and msg.get('tool_calls'):
            result.append({
                "role": "assistant",
                "content": msg.get('content') or None,
                "tool_calls": [
                    {
                        "id": cast(str, tc['id']),
                        "type": "function",
                        "function": {
                            "name": cast(str, tc['name']),
                            "arguments": json.dumps(tc['input']),
                        },
                    }
                    for tc in cast("list[_Msg]", msg['tool_calls'])
                ],
            })
        elif msg['role'] == 'tool':
            result.append({
                "role": "tool",
                "tool_call_id": msg['tool_call_id'],
                "content": msg.get('content', ''),
            })
        else:
            images = cast("list[_Msg]", msg.get('images') or [])
            if images:
                parts: "list[_Msg]" = []
                if msg.get('content'):
                    parts.append({"type": "text", "text": msg['content']})
                for img in images:
                    parts.append({
                        "type": "image_url",
                        "image_url": {"url": f"data:{img['mime_type']};base64,{img['data']}"},
                    })
                result.append({"role": msg['role'], "content": parts})
            else:
                result.append(without_native(msg))
    return result


def _native_message(msg: "_ChatMessage") -> "_Msg":
    native: "_Msg" = {"role": "assistant", "content": msg.content}
    for field in ("reasoning", "reasoning_content"):
        reasoning = getattr(msg, field, None)
        if reasoning is not None:
            native[field] = reasoning
    if msg.tool_calls:
        native["tool_calls"] = [
            {
                "id": tc.id,
                "type": tc.type,
                "function": {"name": tc.function.name, "arguments": tc.function.arguments},
            }
            for tc in msg.tool_calls
        ]
    return native


class OpenAICompatibleClient(ProviderClient):

    CONTENT_FIELD_LABEL: ClassVar[str] = "choices[].message.content"

    PLATFORM: ClassVar[str] = 'openai_compatible'

    LABEL: ClassVar[str] = 'OpenAI-compatible (custom host)'
    DEFAULT_BASE_URL: ClassVar[str] = ''

    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = True

    STREAMS: ClassVar[bool] = True

    RATE_LIMIT_PROVIDER: ClassVar[str] = 'openai'

    TRANSPORT: ClassVar[type] = PlainTransport

    SENDS_THINKING_EXTRA_BODY: ClassVar[bool] = True

    NO_CACHE_BODY: ClassVar[dict[str, object]] = {}

    OUTPUT_CAP_FIELD: ClassVar[str] = 'max_tokens'

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = OPENAI_REASONING_EFFORTS

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = (
        'max_model_len',
        'context_length',
        'max_context_length',
        'context_window',
        'context_size',
        'max_input_tokens',
        'top_provider.context_length',
        'meta.n_ctx',
    )

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        return fetch_openai_compatible_models(host or cls.DEFAULT_BASE_URL, api_key)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model', ''))
        self.platform: str = cast(str, config.get('platform', self.PLATFORM))
        self.socket_abort = SocketAbort()

    def abort(self) -> None:
        self.socket_abort.abort()

    def _api_key(self) -> str:
        from services.llm_service import _resolve_api_key  # noqa: PLC0415

        if not self.REQUIRES_KEY and not self._config.get('api_key'):
            return _UNAUTHENTICATED_PLACEHOLDER_KEY
        return _resolve_api_key(self._config)

    def _get_client(self) -> "_openai_mod.OpenAI":
        from openai import DefaultHttpxClient, OpenAI  # noqa: PLC0415
        from services.llm_service import _app_user_agent  # noqa: PLC0415
        kwargs: dict[str, object] = {
            'api_key': self._api_key(),
            'timeout': None,
            'max_retries': 0,
            'http_client': DefaultHttpxClient(timeout=None, event_hooks=self.socket_abort.hooks()),
            'default_headers': {
                "HTTP-Referer": _APP_URL,
                "X-Title": _APP_TITLE,
                "User-Agent": _app_user_agent(),
            },
        }
        base_url = self._config.get('host')
        if base_url:
            kwargs['base_url'] = base_url
        return cast("Callable[..., _openai_mod.OpenAI]", OpenAI)(**kwargs)

    def _thinking_native(self, level: ThinkingLevel) -> Optional[str]:
        effort = self.REASONING_EFFORTS.get(level)
        if effort:
            logger.info(
                "[THINKING] native flag passed: provider=%s mode=%s native=%s model=%s",
                self.PLATFORM, level.value, effort, self.model,
            )
        return effort

    def _build_openai_tools(self, tools: "list[_Msg]") -> "list[_Msg]":
        return [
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

    @staticmethod
    def _parse_tool_calls(msg: "_ChatMessage") -> "Optional[list[_Msg]]":
        if not msg.tool_calls:
            return None
        calls: "list[_Msg]" = []
        for tc in msg.tool_calls:
            try:
                parsed: object = json.loads(tc.function.arguments) if tc.function.arguments else {}
            except json.JSONDecodeError:
                parsed = {}
            calls.append({'id': tc.id, 'name': tc.function.name, 'input': parsed})
        return calls

    @staticmethod
    def _without_thinking_body(body: dict[str, object]) -> dict[str, object]:
        return {
            k: v for k, v in body.items()
            if k != 'reasoning_effort' and k not in OPENAI_COMPATIBLE_NONE_BODY
        }

    def degrade(self, wire: WireRequest, err: ProviderHttpError) -> WireRequest | None:
        from services.llm_service import _is_thinking_rejection  # noqa: PLC0415

        body = wire.body
        if not _is_thinking_rejection(err, body):
            return None
        effort = body.get('reasoning_effort')
        if effort == 'none':
            logger.info(
                "[THINKING] native flag %r rejected by provider=%s model=%s — retried with minimal",
                effort, self.PLATFORM, self.model,
            )
            return replace(
                wire,
                body={**self._without_thinking_body(body), 'reasoning_effort': OPENAI_NONE_FALLBACK_EFFORT},
            )
        if effort == OPENAI_NONE_FALLBACK_EFFORT:
            logger.info(
                "[THINKING] native flag %r rejected by provider=%s model=%s — retried without",
                effort, self.PLATFORM, self.model,
            )
        else:
            logger.warning(
                "[THINKING] native flag %r rejected by provider=%s model=%s — "
                "retried without, so this call ran at the vendor default",
                effort, self.PLATFORM, self.model,
            )
        return replace(wire, body=self._without_thinking_body(body))

    def _request_url(self, path: str) -> str:
        host = cast(str, self._config.get('host') or '') or 'https://api.openai.com/v1'
        return f"{host.rstrip('/')}{path}"

    def _headers(self) -> dict[str, str]:
        from services.llm_service import _app_user_agent  # noqa: PLC0415

        return {
            'Authorization': f'Bearer {self._api_key()}',
            'Content-Type': 'application/json',
            'Accept': 'application/json',
            'HTTP-Referer': _APP_URL,
            'X-Title': _APP_TITLE,
            'User-Agent': _app_user_agent(),
        }

    def wire(self, dto: ProviderApiRequest) -> WireRequest:
        api_messages = _openai_convert_messages(dto.messages)
        body: dict[str, object] = {
            'model': self.model,
            'messages': [{"role": "system", "content": dto.system}] + api_messages,
            self.OUTPUT_CAP_FIELD: dto.resolve_max_tokens(),
        }
        if dto.tools:
            body['tools'] = self._build_openai_tools(dto.tools)

        effort = self._thinking_native(dto.thinking_mode)
        extra_body: dict[str, object] = {}
        if effort:
            body['reasoning_effort'] = effort
            if self.SENDS_THINKING_EXTRA_BODY and dto.thinking_mode is ThinkingLevel.NONE:
                extra_body.update(OPENAI_COMPATIBLE_NONE_BODY)
        if not dto.cache_prefix:
            extra_body.update(self.NO_CACHE_BODY)
        body.update(extra_body)

        return WireRequest(
            url=self._request_url('/chat/completions'),
            headers=self._headers(),
            body=body,
        )

    def streamed(self, wire: WireRequest) -> WireRequest:
        return replace(
            wire,
            body={**wire.body, 'stream': True, 'stream_options': {'include_usage': True}},
        )

    @staticmethod
    def _fold_choice(acc: dict[str, object]) -> dict[str, object]:
        choices = acc.setdefault('choices', [{}])
        entry = cast('dict[str, object]', cast('list[object]', choices)[0])
        entry.setdefault('index', 0)
        return entry

    @staticmethod
    def _fold_tool_call(assembled: "list[dict[str, object]]", piece: dict[str, object]) -> None:
        index = piece.get('index', 0)
        position = index if isinstance(index, int) and index >= 0 else 0
        while len(assembled) <= position:
            assembled.append({'id': '', 'type': 'function', 'function': {'name': '', 'arguments': ''}})
        call = assembled[position]
        if piece.get('id'):
            call['id'] = piece['id']
        if piece.get('type'):
            call['type'] = piece['type']
        function = piece.get('function')
        if isinstance(function, dict):
            target = cast('dict[str, object]', call.setdefault('function', {}))
            for field in ('name', 'arguments'):
                part = function.get(field)
                if isinstance(part, str):
                    target[field] = str(target.get(field) or '') + part

    def fold(self, acc: dict[str, object], event: dict[str, object]) -> StreamDelta:
        for key in ('id', 'model', 'usage', 'timings'):
            if event.get(key) is not None:
                acc[key] = event[key]
        chunks = event.get('choices')
        if not isinstance(chunks, list) or not chunks:
            return StreamDelta()
        entry = cast('dict[str, object]', chunks[0])
        choice = self._fold_choice(acc)
        if entry.get('finish_reason') is not None:
            choice['finish_reason'] = entry['finish_reason']
        raw_delta = entry.get('delta')
        if not isinstance(raw_delta, dict):
            return StreamDelta()
        delta = cast('dict[str, object]', raw_delta)
        message = cast(
            'dict[str, object]',
            choice.setdefault('message', {'role': 'assistant', 'content': ''}),
        )
        role = delta.get('role')
        if isinstance(role, str) and role:
            message['role'] = role
        text = ''
        thinking = ''
        content = delta.get('content')
        if isinstance(content, str) and content:
            message['content'] = str(message.get('content') or '') + content
            text = content
        for field in ('reasoning', 'reasoning_content'):
            part = delta.get(field)
            if isinstance(part, str) and part:
                message[field] = str(message.get(field) or '') + part
                thinking += part
        pieces = delta.get('tool_calls')
        if isinstance(pieces, list):
            assembled = cast('list[dict[str, object]]', message.setdefault('tool_calls', []))
            for raw in pieces:
                if isinstance(raw, dict):
                    self._fold_tool_call(assembled, cast('dict[str, object]', raw))
        return StreamDelta(text=text, thinking=thinking)

    def parse(self, payload: dict[str, object], latency_ms: int) -> ProviderApiResponse:
        from openai._models import construct_type  # noqa: PLC0415
        from openai.types.chat import ChatCompletion  # noqa: PLC0415
        from services.llm_service import _strip_think_blocks  # noqa: PLC0415

        response = cast("ChatCompletion", construct_type(type_=ChatCompletion, value=payload))

        msg = response.choices[0].message
        text, think_trace = _strip_think_blocks(msg.content or "")
        thinking_block: str | None = None
        for _field in ('reasoning', 'reasoning_content'):
            _val = getattr(msg, _field, None)
            if _val and isinstance(_val, str) and _val.strip():
                thinking_block = _val.strip()
                break
        if thinking_block is None and think_trace:
            thinking_block = think_trace
        finish_reason = response.choices[0].finish_reason
        tool_calls = self._parse_tool_calls(cast("_ChatMessage", msg))

        _completion_details = getattr(response.usage, 'completion_tokens_details', None)
        _reasoning = getattr(_completion_details, 'reasoning_tokens', None) if _completion_details else None

        _prompt_details = getattr(response.usage, 'prompt_tokens_details', None)
        tokens_cache_read = getattr(_prompt_details, 'cached_tokens', None) if _prompt_details else None
        timings = getattr(response, 'timings', None)
        if isinstance(timings, dict):
            if tokens_cache_read is None:
                _cache_n = timings.get('cache_n')
                if isinstance(_cache_n, int):
                    tokens_cache_read = _cache_n
            prefill_ms = timings.get('prompt_ms')
            decode_ms = timings.get('predicted_ms')
        else:
            prefill_ms = None
            decode_ms = None

        prompt_tokens = cast(_COMPLETION_USAGE, response.usage).prompt_tokens
        tokens_input = prompt_tokens - (tokens_cache_read or 0)

        log_fn = logger.info if (text and text.strip()) or tool_calls else logger.warning
        log_fn(
            "[%s] model=%s tokens=%d+%d latency=%dms finish=%s%s",
            type(self).__name__,
            response.model,
            prompt_tokens,
            cast(_COMPLETION_USAGE, response.usage).completion_tokens,
            latency_ms,
            finish_reason,
            f" tools={len(tool_calls)}" if tool_calls else "",
        )

        return ProviderApiResponse(
            text=text,
            model=response.model,
            provider='openai',
            tokens_input=tokens_input,
            tokens_output=cast(_COMPLETION_USAGE, response.usage).completion_tokens,
            tokens_thinking=_reasoning,
            tokens_cache_read=tokens_cache_read,
            latency_ms=latency_ms,
            prefill_ms=prefill_ms,
            decode_ms=decode_ms,
            tool_calls=tool_calls,
            stop_reason=finish_reason,
            thinking_block=thinking_block,
            response_code=200,
            native=_native_message(cast("_ChatMessage", msg)),
        )

    def get_context_limit(self) -> int | None:
        if hasattr(self, '_cached_context_limit'):
            return self._cached_context_limit

        self._cached_context_limit: int | None = self._probe_context_window()
        return self._cached_context_limit

    def _probe_context_window(self) -> int | None:
        window = self._window_from_models_endpoint()
        return window if window is not None else self._probe_via_ping()

    def _window_from_models_entry(self, entry: object) -> int | None:
        data = _as_dict(entry)
        for path in self.WINDOW_FIELDS:
            window = _positive_int(_resolve_path(data, path))
            if window is not None:
                return window
        return None

    def _window_from_models_endpoint(self) -> int | None:
        if not self.WINDOW_FIELDS:
            return None
        try:
            with self._get_client() as client:
                entries = list(client.models.list())
        except Exception as exc:
            logger.warning(
                "[%s] /models unavailable for window detection on model=%s: %s",
                type(self).__name__, self.model, exc,
            )
            return None

        entry = _select_models_entry(entries, self.model)
        return self._window_from_models_entry(entry) if entry is not None else None

    def _probe_via_ping(self) -> int | None:
        import openai as openai_mod  # noqa: PLC0415

        try:
            with self._get_client() as client:
                create = cast(
                    "Callable[..., _openai_mod.types.chat.ChatCompletion]",
                    client.chat.completions.create,
                )
                resp = create(
                    model=self.model,
                    messages=[{
                        "role": "user",
                        "content": "Do NOT think, answer immediately with 'pong'.",
                    }],
                    max_tokens=5,
                )
        except openai_mod.APIStatusError as exc:
            window = DEFAULT_WINDOW
            logger.warning(
                "[%s] Context-window ping for model=%s was refused with "
                "HTTP %s (%s) — the host is up, so sizing it at %d",
                type(self).__name__, self.model, exc.status_code, exc, window,
            )
            return window
        except Exception as exc:
            logger.warning(
                "[%s] Context-window ping failed for model=%s: %s",
                type(self).__name__, self.model, exc,
            )
            return None

        usage = getattr(resp, 'usage', None)
        prompt_tokens = getattr(usage, 'prompt_tokens', None) if usage else None
        if not isinstance(prompt_tokens, int):
            logger.warning(
                "[%s] Context-window ping for model=%s returned no usage — "
                "treating the host as unusable, leaving the window unset",
                type(self).__name__, self.model,
            )
            return None
        LlmLogService.record(ProviderApiResponse(
            text='', model=getattr(resp, 'model', None) or self.model, provider='openai',
            tokens_input=prompt_tokens, tokens_output=getattr(usage, 'completion_tokens', None),
        ))

        reported = self._window_from_response(resp)
        window = reported if reported is not None else DEFAULT_WINDOW
        source = 'response' if reported is not None else 'DEFAULT_WINDOW'
        logger.info(
            "[%s] Context-window ping ok for model=%s (prompt_tokens=%d) — window=%d (%s)",
            type(self).__name__, self.model, prompt_tokens, window, source,
        )
        return window

    @staticmethod
    def _window_from_response(resp: object) -> int | None:
        model_info = getattr(resp, 'model_info', None)
        if isinstance(model_info, dict):
            for key in ('context_length', 'n_ctx', 'max_context_length'):
                val = model_info.get(key)
                if isinstance(val, int) and val > 0:
                    return val
        for attr in ('context_length', 'n_ctx'):
            val = getattr(resp, attr, None)
            if isinstance(val, int) and val > 0:
                return val
        return None
