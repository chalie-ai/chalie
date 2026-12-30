from __future__ import annotations

import logging
import re
import time
from typing import TYPE_CHECKING, ClassVar, Optional, cast
from uuid import uuid4

import httpx

if TYPE_CHECKING:
    from collections.abc import Callable
    from typing import IO, Protocol, TypedDict

    class _GenCfg(TypedDict, total=False):
        system_instruction: str
        max_output_tokens: int
        response_mime_type: str
        tools: list[object]
        thinking_config: object

    class _GenaiTypes(Protocol):
        def ThinkingConfig(self, **kwargs: object) -> object: ...
        def Tool(self, **kwargs: object) -> object: ...
        def GenerateContentConfig(self, **kwargs: object) -> object: ...
        def Schema(self, **kwargs: object) -> object: ...
        def FunctionDeclaration(self, **kwargs: object) -> object: ...

    class _Genai(Protocol):
        types: _GenaiTypes

        def Client(self, **kwargs: object) -> "_GenaiClient": ...

    class _GenaiModels(Protocol):
        def generate_content(self, **kwargs: object) -> "_GenResponse": ...
        def get(self, *, model: str) -> "_ModelInfo": ...

    class _FileStatus(Protocol):
        message: "str | None"

    class _GenaiFile(Protocol):
        name: str
        uri: str
        state: object
        error: "_FileStatus | None"

    class _GenaiFiles(Protocol):
        def upload(self, *, file: "IO[bytes]", config: dict[str, object]) -> "_GenaiFile": ...
        def get(self, *, name: str) -> "_GenaiFile": ...
        def delete(self, *, name: str) -> object: ...

    class _GenaiClient(Protocol):
        models: _GenaiModels
        files: _GenaiFiles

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
from exceptions import (
    ContextLimit,
    ProviderResponseError,
    RateLimitError,
)
from services.llm_clients import media
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.model_efforts import effort_for
from services.llm_clients.retry_after import retry_after_from_exc
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import (
    GEMINI_3_PRO_THINKING_LEVELS,
    GEMINI_3_THINKING_LEVELS,
    GEMINI_NONE_FALLBACK_BUDGET,
    GEMINI_RETRYABLE_THINKING_LEVELS,
    GEMINI_THINKING_BUDGETS,
)
from services.llm_clients.uploads import CallUploads
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    is_token_limit_message,
    native_message,
)

logger = logging.getLogger(__name__)

_FILE_POLL_S = 5.0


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


def _gemini_plain_parts(
    msg: dict[str, object], role: str,
    upload_video: "Callable[[dict[str, object]], dict[str, object]]",
) -> dict[str, object]:
    parts: list[dict[str, object]] = [{"text": msg.get('content', '')}]
    for img in cast(list[dict[str, object]], msg.get('images') or []):
        if media.is_video(img):
            parts.append(upload_video(img))
        else:
            parts.append({
                "inline_data": {"mime_type": img['mime_type'], "data": img['data']},
            })
    return {"role": role, "parts": parts}


def _gemini_convert_messages(
    messages: list[dict[str, object]],
    upload_video: "Callable[[dict[str, object]], dict[str, object]]",
) -> list[dict[str, object]]:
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
            result.append(_gemini_plain_parts(msg, role, upload_video))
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
        return {} if root is not None else {'type': 'object', 'properties': {}}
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
        return {'type': 'object'}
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
    return out


class GeminiClient(ProviderClient):
    """Google Gemini API thin client."""

    CONTENT_FIELD_LABEL: ClassVar[str] = "candidates[].content.parts[].text"

    PLATFORM: ClassVar[str] = 'gemini'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'google'
    LABEL: ClassVar[str] = 'Google Gemini'
    GROUP: ClassVar[str] = 'frontier'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('google',)
    DEFAULT_BASE_URL: ClassVar[str] = ''
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = ()
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = False

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_gemini_models  # noqa: PLC0415
        return fetch_gemini_models(api_key)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model', 'gemini-2.5-flash'))
        self._format: str = cast(str, config.get('format', 'text'))
        self._abort = SocketAbort()
        self._uploads = CallUploads(config)

    def abort(self) -> None:
        self._abort.abort()

    def delete_upload(self, file_id: str) -> None:
        genai = self._get_sdk()
        with httpx.Client(timeout=None, event_hooks=self._abort.hooks()) as http:
            self._get_client(genai, http).files.delete(name=file_id)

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

    def _uses_thinking_levels(self) -> bool:
        match = re.search(r'gemini-(\d+)', self.model)
        return match is not None and int(match.group(1)) >= 3

    def _thinking_native(self, genai: "_Genai", level: ThinkingLevel, cfg: "_GenCfg") -> None:
        if self._uses_thinking_levels():
            levels = GEMINI_3_PRO_THINKING_LEVELS if '-pro' in self.model else GEMINI_3_THINKING_LEVELS
            native_level = effort_for(self.MODELS_DEV_PROVIDER, self.model, level) or levels.get(level)
            if native_level is not None:
                cfg['thinking_config'] = genai.types.ThinkingConfig(
                    thinking_level=native_level, include_thoughts=True,
                )
                logger.info(
                    "[THINKING] native flag passed: provider=gemini mode=%s model=%s thinking_level=%s",
                    level.value, self.model, native_level,
                )
            return
        if level == ThinkingLevel.LOW:
            cfg['thinking_config'] = genai.types.ThinkingConfig(include_thoughts=True)
            logger.info(
                "[THINKING] native flag passed: provider=gemini mode=%s model=%s include_thoughts=true",
                level.value, self.model,
            )
            return
        budget = GEMINI_THINKING_BUDGETS.get(level)
        if budget is not None:
            cfg['thinking_config'] = (
                genai.types.ThinkingConfig(thinking_budget=budget, include_thoughts=True)
                if budget > 0
                else genai.types.ThinkingConfig(thinking_budget=budget)
            )
            logger.info(
                "[THINKING] native flag passed: provider=gemini mode=%s model=%s budget=%d",
                level.value, self.model, budget,
            )

    def _build_gen_config(self, genai: "_Genai", system: str, tools: Optional[list[dict[str, object]]],
                          thinking_mode: ThinkingLevel, max_output_tokens: int) -> "_GenCfg":
        cfg: "_GenCfg" = {'system_instruction': system, 'max_output_tokens': max_output_tokens}
        if self._format == 'json' and not tools:
            cfg['response_mime_type'] = 'application/json'
        if tools:
            cfg['tools'] = [
                genai.types.Tool(function_declarations=[
                    genai.types.FunctionDeclaration(
                        name=cast(str, t['name']),
                        description=cast(str, t.get('description', '')),
                        parameters=_gemini_clean_schema(t.get('input_schema')),
                    )
                    for t in tools
                ])
            ]
        self._thinking_native(genai, thinking_mode, cfg)
        return cfg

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

    def _thinking_fallback(self, gen_cfg: "_GenCfg") -> tuple[bool, Optional[int], Optional[str]]:
        thinking_config = gen_cfg.get('thinking_config')
        native_level = getattr(thinking_config, 'thinking_level', None)
        if isinstance(native_level, str) and native_level:
            sent_level = str(getattr(native_level, 'value', native_level)).lower()
            logger.info(
                "[THINKING] native flag rejected by provider=gemini model=%s thinking_level=%s",
                self.model, sent_level,
            )
            if sent_level in GEMINI_RETRYABLE_THINKING_LEVELS:
                return True, None, 'low'
            return True, None, None
        budget = int(getattr(thinking_config, 'thinking_budget', 0) or 0)
        logger.info(
            "[THINKING] native flag rejected by provider=gemini model=%s budget=%d",
            self.model, budget,
        )
        if budget == 0:
            return True, GEMINI_NONE_FALLBACK_BUDGET, None
        return True, None, None

    def _classify_and_raise(self, exc: Exception, gen_cfg: "_GenCfg") -> tuple[bool, Optional[int], Optional[str]]:
        exc_code = getattr(exc, 'code', None)
        exc_status = getattr(exc, 'status', None) or ''
        exc_str = str(exc).lower()

        retry_after = retry_after_from_exc(exc)

        if exc_code == 429 or exc_status == 'RESOURCE_EXHAUSTED' or '429' in str(exc):
            raise RateLimitError(str(exc), provider='gemini', retry_after_s=retry_after) from exc

        if exc_code is not None and exc_code >= 500:
            raise ProviderResponseError(
                f"Gemini server error: {exc}", response_code=exc_code, provider='gemini',
                retry_after_s=retry_after,
            ) from exc

        if (
            exc_code == 400 and exc_status == 'INVALID_ARGUMENT'
            and is_token_limit_message(getattr(exc, 'message', None))
        ):
            raise ContextLimit(
                f"Gemini rejected payload (token limit): {exc}",
                provider='gemini',
            ) from exc

        if 'thinking_config' in gen_cfg and (
            'thinking' in exc_str or 'unsupported' in exc_str
        ):
            return self._thinking_fallback(gen_cfg)

        if exc_code == 400 and exc_status == 'INVALID_ARGUMENT':
            logger.warning(
                "[GeminiClient] 400 INVALID_ARGUMENT not matched as token-limit "
                "(msg=%r); propagating. Add matching string to TOKEN_LIMIT_STRINGS "
                "if this is a size rejection.",
                getattr(exc, 'message', str(exc))[:200],
            )
            raise ProviderResponseError(
                f"Gemini 400 INVALID_ARGUMENT: {exc}", response_code=400, provider='gemini',
                retry_after_s=retry_after,
            ) from exc

        if isinstance(exc_code, int) and 400 <= exc_code < 500:
            raise ProviderResponseError(
                str(exc), response_code=exc_code, provider='gemini', retry_after_s=retry_after,
            ) from exc

        return False, None, None

    def _upload_video(self, client: "_GenaiClient", img: dict[str, object], files: list["_GenaiFile"]) -> dict[str, object]:
        mime = cast(str, img['mime_type'])
        handle = cast("IO[bytes]", img['file'])
        handle.seek(0)
        try:
            file = client.files.upload(file=handle, config={"mime_type": mime})
        except Exception as exc:
            self._classify_and_raise(exc, {})
            raise
        self._uploads.add(file.name)
        files.append(file)
        return {"file_data": {"file_uri": file.uri, "mime_type": mime}}

    def _await_file(self, client: "_GenaiClient", file: "_GenaiFile") -> None:
        while file.state == 'PROCESSING':
            self._abort.wait(_FILE_POLL_S)
            try:
                file = client.files.get(name=file.name)
            except Exception as exc:
                self._classify_and_raise(exc, {})
                raise
        if file.state != 'ACTIVE':
            error = file.error
            message = error.message if error is not None and error.message else str(error or file.state)
            raise ProviderResponseError(message, response_code=422, provider='gemini')

    def _generate_with_fallback(self, client: "_GenaiClient", genai: "_Genai", contents: object, gen_cfg: "_GenCfg") -> object:
        try:
            return client.models.generate_content(
                model=self.model,
                contents=contents,
                config=genai.types.GenerateContentConfig(**gen_cfg),
            )
        except Exception as exc:
            do_retry, retry_budget, retry_level = self._classify_and_raise(exc, gen_cfg)
            if not do_retry:
                raise
            fallback = gen_cfg.copy()
            fallback.pop('thinking_config', None)
            if retry_budget is not None:
                fallback['thinking_config'] = genai.types.ThinkingConfig(
                    thinking_budget=retry_budget, include_thoughts=True,
                )
            elif retry_level is not None:
                fallback['thinking_config'] = genai.types.ThinkingConfig(
                    thinking_level=retry_level, include_thoughts=True,
                )
            logger.info(
                "[THINKING] provider=gemini model=%s — retried with budget=%s level=%s",
                self.model, retry_budget, retry_level,
            )
            return self._generate_with_fallback(client, genai, contents, fallback)

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        genai = self._get_sdk()
        start = time.time()

        with self._uploads, httpx.Client(timeout=None, event_hooks=self._abort.hooks()) as http:
            client = self._get_client(genai, http)
            files: list["_GenaiFile"] = []
            contents = _gemini_convert_messages(
                dto.messages, lambda img: self._upload_video(client, img, files),
            )
            for file in files:
                self._await_file(client, file)
            gen_cfg = self._build_gen_config(genai, dto.system, dto.tools, dto.thinking_mode, dto.resolve_max_tokens())
            response = self._generate_with_fallback(client, genai, contents, gen_cfg)
        latency_ms = int((time.time() - start) * 1000)
        text, tool_calls, finish_reason, thinking_block = self._parse_response(cast("_GenResponse", response))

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
            native=_native_content(cast("_GenResponse", response)),
        )

    def get_context_limit(self) -> int | None:
        if hasattr(self, '_cached_context_limit'):
            return self._cached_context_limit
        try:
            genai = self._get_sdk()
            with httpx.Client(timeout=None, event_hooks=self._abort.hooks()) as http:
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
