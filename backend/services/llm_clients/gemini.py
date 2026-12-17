from __future__ import annotations

import logging
import re
from dataclasses import replace
from typing import TYPE_CHECKING, ClassVar, Optional, cast
from uuid import uuid4

import httpx

if TYPE_CHECKING:
    from typing import Protocol

    class _Genai(Protocol):
        def Client(self, **kwargs: object) -> "_GenaiClient": ...

    class _GenaiModels(Protocol):
        def generate_content(self, **kwargs: object) -> "_GenResponse": ...
        def get(self, *, model: str) -> "_ModelInfo": ...

    class _GenaiClient(Protocol):
        models: _GenaiModels

    class _ModelInfo(Protocol):
        input_token_limit: "int | None"

    class _Candidate(Protocol):
        content: object
        finish_reason: object

    class _GenResponse(Protocol):
        candidates: "list[_Candidate] | None"

    class _FunctionCall(Protocol):
        id: "str | None"
        name: str
        args: dict[str, object]

    class _Part(Protocol):
        text: str
        function_call: "_FunctionCall | None"
        thought: bool

        def model_dump(self, *, exclude_none: bool) -> dict[str, object]: ...

    class _Content(Protocol):
        parts: "list[_Part] | None"

from configs.enums.thinking_level import ThinkingLevel
from contracts.provider_client import ProviderClient
from exceptions import ProviderResponseError
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import (
    GEMINI_3_PRO_THINKING_LEVELS,
    GEMINI_3_THINKING_LEVELS,
    GEMINI_NONE_FALLBACK_BUDGET,
    GEMINI_RETRYABLE_THINKING_LEVELS,
    GEMINI_THINKING_BUDGETS,
)
from services.llm_transport import PlainTransport, ProviderHttpError, StreamDelta, WireRequest
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    native_message,
)

logger = logging.getLogger(__name__)

def _gemini_tool_response(msg: dict[str, object]) -> dict[str, object]:
    return {
        "function_response": {
            "name": msg.get('name', ''),
            "response": {"content": msg.get('content', '')},
        }
    }


def _gemini_assistant_parts(msg: dict[str, object]) -> dict[str, object]:
    parts: list[dict[str, object]] = []
    text = msg.get('content', '')
    if text:
        parts.append({"text": text})
    for tc in cast(list[dict[str, object]], msg['tool_calls']):
        parts.append({
            "function_call": {"name": tc['name'], "args": tc['input']},
        })
    return {"role": "model", "parts": parts}


def _gemini_plain_parts(msg: dict[str, object], role: str) -> dict[str, object]:
    parts: list[dict[str, object]] = [{"text": msg.get('content', '')}]
    for img in cast(list[dict[str, object]], msg.get('images') or []):
        parts.append({
            "inline_data": {"mime_type": img['mime_type'], "data": img['data']},
        })
    return {"role": role, "parts": parts}


def _gemini_convert_messages(messages: list[dict[str, object]]) -> list[dict[str, object]]:
    result: list[dict[str, object]] = []
    for index, msg in enumerate(messages):
        role = "model" if msg['role'] == 'assistant' else cast(str, msg['role'])
        native = native_message(msg, 'gemini')
        if native is not None:
            result.append(native)
        elif msg['role'] == 'tool':
            if index and messages[index - 1]['role'] == 'tool':
                cast(list[dict[str, object]], result[-1]['parts']).append(_gemini_tool_response(msg))
            else:
                result.append({"role": "user", "parts": [_gemini_tool_response(msg)]})
        elif msg['role'] == 'assistant' and msg.get('tool_calls'):
            result.append(_gemini_assistant_parts(msg))
        else:
            result.append(_gemini_plain_parts(msg, role))
    return result


def _accumulate_part(part: object, text_parts: list[str], tool_calls: list[dict[str, object]], thinking_parts: list[str]) -> None:
    if getattr(part, 'thought', False):
        text = getattr(part, 'text', None)
        if text:
            thinking_parts.append(text)
        return
    if getattr(part, 'text', None):
        text_parts.append(cast("_Part", part).text)
    fc = getattr(part, 'function_call', None)
    if fc:
        tool_calls.append({
            'id': getattr(fc, 'id', None) or f"gemini_{cast('_FunctionCall', fc).name}_{uuid4().hex[:8]}",
            'name': cast("_FunctionCall", fc).name,
            'input': dict(cast("_FunctionCall", fc).args) if cast("_FunctionCall", fc).args else {},
        })


def _native_content(response: "_GenResponse") -> Optional[dict[str, object]]:
    if not response.candidates:
        return None
    return {
        "role": "model",
        "parts": [
            part.model_dump(exclude_none=True)
            for part in cast("_Content", response.candidates[0].content).parts or []
        ],
    }


GEMINI_STRING_FORMATS: frozenset[str] = frozenset({'enum', 'date-time'})

GEMINI_NUMBER_FORMATS: frozenset[str] = frozenset({'int32', 'int64', 'float', 'double'})


def _gemini_clean_schema(schema: object, root: object = None, expanding: tuple[str, ...] = ()) -> dict[str, object]:
    if not isinstance(schema, dict) or not schema:
        return {} if root is not None else {'type': 'OBJECT', 'properties': {}}
    if root is None:
        root = schema
    ref = schema.get('$ref')
    if isinstance(ref, str):
        for prefix, defs_key in (('#/$defs/', '$defs'), ('#/definitions/', 'definitions')):
            if ref.startswith(prefix):
                defs = root.get(defs_key) if isinstance(root, dict) else None
                defn = defs.get(ref[len(prefix):]) if isinstance(defs, dict) else None
                if isinstance(defn, dict) and ref not in expanding:
                    return _gemini_clean_schema(defn, root, expanding + (ref,))
                break
        return {'type': 'OBJECT'}
    alloff = schema.get('allOf')
    if isinstance(alloff, list) and len(alloff) == 1 and isinstance(alloff[0], dict):
        merged = dict(alloff[0])
        merged.update(schema)
        del merged['allOf']
        return _gemini_clean_schema(merged, root, expanding)
    if 'allOf' in schema:
        schema = {k: v for k, v in schema.items() if k != 'allOf'}
    one_of = schema.get('oneOf')
    if isinstance(one_of, list) and 'anyOf' not in schema:
        schema = {**schema, 'anyOf': one_of}
    type_value = schema.get('type')
    if isinstance(type_value, list):
        types = [t for t in type_value if t != 'null']
        if types:
            schema = {**schema, 'type': types[0], 'nullable': True}
        else:
            schema = {k: v for k, v in schema.items() if k != 'type'}
    const = schema.get('const')
    if isinstance(const, str) and 'enum' not in schema:
        schema = {**schema, 'enum': [const]}
    out: dict[str, object] = {
        key: schema[key]
        for key in ('type', 'format', 'title', 'description', 'nullable', 'minItems', 'maxItems',
                    'minProperties', 'maxProperties', 'minimum', 'maximum', 'minLength', 'maxLength',
                    'pattern', 'propertyOrdering', 'default', 'example')
        if key in schema
    }
    out_type = out.get('type')
    if out_type == 'string':
        allowed_formats: frozenset[str] = GEMINI_STRING_FORMATS
    elif out_type in ('number', 'integer'):
        allowed_formats = GEMINI_NUMBER_FORMATS
    else:
        allowed_formats = frozenset()
    if out.get('format') not in allowed_formats:
        out.pop('format', None)
    enum_values = schema.get('enum')
    if isinstance(enum_values, list):
        out['enum'] = [str(value) for value in enum_values]
    items = schema.get('items')
    if isinstance(items, dict):
        out['items'] = _gemini_clean_schema(items, root, expanding)
    properties = schema.get('properties')
    if isinstance(properties, dict):
        out['properties'] = {
            name: _gemini_clean_schema(prop, root, expanding)
            for name, prop in properties.items()
            if isinstance(prop, dict)
        }
    required = schema.get('required')
    out_properties = out.get('properties')
    if isinstance(required, list) and isinstance(out_properties, dict):
        filtered = [name for name in required if isinstance(name, str) and name in out_properties]
        if filtered:
            out['required'] = filtered
    any_of = schema.get('anyOf')
    if isinstance(any_of, list):
        members = [
            cleaned for cleaned in
            (_gemini_clean_schema(member, root, expanding) for member in any_of)
            if cleaned
        ]
        if members:
            out['anyOf'] = members
    if 'type' not in out and 'properties' in out:
        out['type'] = 'object'
    final_type = out.get('type')
    if isinstance(final_type, str):
        out['type'] = final_type.upper()
    return out


class GeminiClient(ProviderClient):
    """Google Gemini API thin client."""

    CONTENT_FIELD_LABEL: ClassVar[str] = "candidates[].content.parts[].text"

    PLATFORM: ClassVar[str] = 'gemini'
    LABEL: ClassVar[str] = 'Google Gemini'
    DEFAULT_BASE_URL: ClassVar[str] = ''
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = False

    STREAMS: ClassVar[bool] = True

    RATE_LIMIT_PROVIDER: ClassVar[str] = 'gemini'

    TRANSPORT: ClassVar[type] = PlainTransport

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        from services.provider_probe import fetch_gemini_models  # noqa: PLC0415
        return fetch_gemini_models(api_key)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model', 'gemini-2.5-flash'))
        self._format: str = cast(str, config.get('format', 'text'))
        self.socket_abort = SocketAbort()

    def abort(self) -> None:
        self.socket_abort.abort()

    def _get_sdk(self) -> "_Genai":
        try:
            from google import genai  # noqa: PLC0415
            return cast("_Genai", genai)
        except ImportError:
            raise RuntimeError(
                "google-genai package is not installed. Run: pip install google-genai"
            )

    def _get_client(self, genai: "_Genai", http: httpx.Client) -> "_GenaiClient":
        from services.llm_service import _resolve_api_key, _app_user_agent  # noqa: PLC0415
        return genai.Client(
            api_key=_resolve_api_key(self._config),
            http_options={"headers": {"User-Agent": _app_user_agent()}, "httpx_client": http},
        )

    def _api_key(self) -> str:
        from services.llm_service import _resolve_api_key  # noqa: PLC0415
        return _resolve_api_key(self._config)

    def _headers(self) -> dict[str, str]:
        from services.llm_service import _app_user_agent  # noqa: PLC0415
        return {
            'x-goog-api-key': self._api_key(),
            'Content-Type': 'application/json',
            'User-Agent': _app_user_agent(),
        }

    def _request_url(self) -> str:
        host = cast(str, self._config.get('host') or '') or self.DEFAULT_BASE_URL or 'https://generativelanguage.googleapis.com'
        return f"{host.rstrip('/')}/v1beta/models/{self.model}:generateContent"

    def _uses_thinking_levels(self) -> bool:
        match = re.search(r'gemini-(\d+)', self.model)
        return match is not None and int(match.group(1)) >= 3

    def _thinking_native(self, level: ThinkingLevel) -> dict[str, object]:
        if self._uses_thinking_levels():
            levels = GEMINI_3_PRO_THINKING_LEVELS if '-pro' in self.model else GEMINI_3_THINKING_LEVELS
            native_level = levels.get(level)
            if native_level is not None:
                logger.info(
                    "[THINKING] native flag passed: provider=gemini mode=%s model=%s thinking_level=%s",
                    level.value, self.model, native_level,
                )
                return {'thinking_level': native_level.upper(), 'include_thoughts': True}
            return {}
        if level == ThinkingLevel.LOW:
            logger.info(
                "[THINKING] native flag passed: provider=gemini mode=%s model=%s include_thoughts=true",
                level.value, self.model,
            )
            return {'include_thoughts': True}
        budget = GEMINI_THINKING_BUDGETS.get(level)
        if budget is not None:
            logger.info(
                "[THINKING] native flag passed: provider=gemini mode=%s model=%s budget=%d",
                level.value, self.model, budget,
            )
            return (
                {'thinking_budget': budget, 'include_thoughts': True}
                if budget > 0
                else {'thinking_budget': budget}
            )
        return {}

    def wire(self, dto: ProviderApiRequest) -> WireRequest:
        generation_config: dict[str, object] = {'maxOutputTokens': dto.resolve_max_tokens()}
        if self._format == 'json' and not dto.tools:
            generation_config['responseMimeType'] = 'application/json'
        thinking_config = self._thinking_native(dto.thinking_mode)
        if thinking_config:
            generation_config['thinkingConfig'] = thinking_config

        body: dict[str, object] = {
            'contents': _gemini_convert_messages(dto.messages),
            'systemInstruction': {'parts': [{'text': dto.system}], 'role': 'user'},
        }
        if dto.tools:
            body['tools'] = [{
                'functionDeclarations': [
                    {
                        'name': cast(str, t['name']),
                        'description': cast(str, t.get('description', '')),
                        'parameters': _gemini_clean_schema(t.get('input_schema')),
                    }
                    for t in dto.tools
                ],
            }]
        body['generationConfig'] = generation_config

        return WireRequest(
            url=self._request_url(),
            headers=self._headers(),
            body=body,
        )

    def streamed(self, wire: WireRequest) -> WireRequest:
        return replace(
            wire, url=wire.url.replace(':generateContent', ':streamGenerateContent?alt=sse'),
        )

    @staticmethod
    def _fold_candidate(acc: dict[str, object]) -> dict[str, object]:
        candidates = cast(
            'list[dict[str, object]]',
            acc.setdefault('candidates', [{'content': {'role': 'model', 'parts': []}}]),
        )
        return candidates[0]

    def fold(self, acc: dict[str, object], event: dict[str, object]) -> StreamDelta:
        for key in ('modelVersion', 'responseId', 'usageMetadata'):
            if event.get(key) is not None:
                acc[key] = event[key]
        candidates = event.get('candidates')
        if not isinstance(candidates, list) or not candidates:
            return StreamDelta()
        first = candidates[0]
        if not isinstance(first, dict):
            return StreamDelta()
        entry = self._fold_candidate(acc)
        finish = first.get('finishReason')
        if finish is not None:
            entry['finishReason'] = finish
        content = first.get('content')
        raw_parts = content.get('parts') if isinstance(content, dict) else None
        if not isinstance(raw_parts, list):
            return StreamDelta()
        target = cast('dict[str, object]', entry.setdefault('content', {'role': 'model'}))
        parts = cast('list[dict[str, object]]', target.setdefault('parts', []))
        out = ''
        thinking = ''
        for raw in raw_parts:
            if not isinstance(raw, dict):
                continue
            part = dict(raw)
            text = part.get('text')
            last = parts[-1] if parts else None
            if (
                isinstance(text, str)
                and isinstance(last, dict)
                and isinstance(last.get('text'), str)
                and bool(part.get('thought')) == bool(last.get('thought'))
            ):
                last['text'] = str(last['text']) + text
            else:
                parts.append(part)
            if not isinstance(text, str):
                continue
            if part.get('thought'):
                thinking += text
            else:
                out += text
        return StreamDelta(text=out, thinking=thinking)

    def _parse_response(self, response: "_GenResponse") -> tuple[str, Optional[list[dict[str, object]]], Optional[str], Optional[str]]:
        text_parts: list[str] = []
        tool_calls: list[dict[str, object]] = []
        thinking_parts: list[str] = []
        candidate = response.candidates[0] if response.candidates else None
        if candidate is not None:
            for part in (cast("_Content", candidate.content).parts or []):
                _accumulate_part(part, text_parts, tool_calls, thinking_parts)
        finish_reason = str(candidate.finish_reason) if candidate and candidate.finish_reason else None
        thinking_block = '\n'.join(thinking_parts) or None
        return '\n'.join(text_parts), tool_calls or None, finish_reason, thinking_block

    def parse(self, payload: dict[str, object], latency_ms: int) -> ProviderApiResponse:
        from google.genai import types  # noqa: PLC0415

        response = cast(
            "_GenResponse",
            types.GenerateContentResponse._from_response(response=payload, kwargs={'config': None}),
        )
        text, tool_calls, finish_reason, thinking_block = self._parse_response(response)

        if not text and not tool_calls:
            raise ProviderResponseError(
                f"Empty Gemini response (finish_reason={finish_reason})",
                response_code=200, provider='gemini',
            )

        usage = getattr(response, 'usage_metadata', None)
        prompt_tokens = getattr(usage, 'prompt_token_count', None) if usage else None
        candidates_tokens = getattr(usage, 'candidates_token_count', None) if usage else None
        tokens_thinking = getattr(usage, 'thoughts_token_count', None) if usage else None
        tokens_output = None if candidates_tokens is None else candidates_tokens + (tokens_thinking or 0)
        tokens_cache_read = getattr(usage, 'cached_content_token_count', None) if usage else None
        tokens_input = None if prompt_tokens is None else prompt_tokens - (tokens_cache_read or 0)

        logger.info(
            "[GeminiClient] model=%s tokens=%s+%s latency=%dms%s",
            self.model, tokens_input, tokens_output, latency_ms,
            f" tools={len(tool_calls)}" if tool_calls else "",
        )

        return ProviderApiResponse(
            text=text,
            model=self.model,
            provider='gemini',
            tokens_input=tokens_input,
            tokens_output=tokens_output,
            tokens_thinking=tokens_thinking,
            tokens_cache_read=tokens_cache_read,
            latency_ms=latency_ms,
            tool_calls=tool_calls,
            stop_reason=finish_reason,
            thinking_block=thinking_block,
            response_code=200,
            native=_native_content(response),
        )

    def degrade(self, wire: WireRequest, err: ProviderHttpError) -> WireRequest | None:
        error = str(err).lower()
        if 'thinking' not in error and 'unsupported' not in error:
            return None
        generation = wire.body.get('generationConfig')
        if not isinstance(generation, dict):
            return None
        thinking_config = generation.get('thinkingConfig')
        if not isinstance(thinking_config, dict):
            return None
        without_thinking = {k: v for k, v in generation.items() if k != 'thinkingConfig'}
        level = thinking_config.get('thinking_level')
        if isinstance(level, str) and level:
            sent_level = level.lower()
            logger.info(
                "[THINKING] native flag rejected by provider=gemini model=%s thinking_level=%s",
                self.model, sent_level,
            )
            if sent_level in GEMINI_RETRYABLE_THINKING_LEVELS:
                logger.info(
                    "[THINKING] provider=gemini model=%s — retried with thinking_level=%s",
                    self.model, 'low',
                )
                return replace(wire, body={
                    **wire.body,
                    'generationConfig': {
                        **generation,
                        'thinkingConfig': {'thinking_level': 'LOW', 'include_thoughts': True},
                    },
                })
            return replace(wire, body={**wire.body, 'generationConfig': without_thinking})
        budget = int(thinking_config.get('thinking_budget', 0) or 0)
        logger.info(
            "[THINKING] native flag rejected by provider=gemini model=%s budget=%d",
            self.model, budget,
        )
        if budget == 0:
            logger.info(
                "[THINKING] provider=gemini model=%s — retried with budget=%d",
                self.model, GEMINI_NONE_FALLBACK_BUDGET,
            )
            return replace(wire, body={
                **wire.body,
                'generationConfig': {
                    **generation,
                    'thinkingConfig': {
                        'thinking_budget': GEMINI_NONE_FALLBACK_BUDGET, 'include_thoughts': True,
                    },
                },
            })
        return replace(wire, body={**wire.body, 'generationConfig': without_thinking})

    def get_context_limit(self) -> int | None:
        if hasattr(self, '_cached_context_limit'):
            return self._cached_context_limit
        try:
            genai = self._get_sdk()
            with httpx.Client(timeout=None, event_hooks=self.socket_abort.hooks()) as http:
                model_info = self._get_client(genai, http).models.get(model=self.model)
            reported = model_info.input_token_limit
        except Exception as exc:
            logger.warning(
                "[GeminiClient] Could not size model=%s: %s — leaving the window "
                "unset; the next send re-probes it", self.model, exc,
            )
            self._cached_context_limit: int | None = None
            return self._cached_context_limit

        if isinstance(reported, int) and reported > 0:
            self._cached_context_limit = reported
        else:
            self._cached_context_limit = DEFAULT_WINDOW
            logger.info(
                "[GeminiClient] No input_token_limit reported for model=%s — "
                "using DEFAULT_WINDOW %d", self.model, self._cached_context_limit,
            )
        return self._cached_context_limit