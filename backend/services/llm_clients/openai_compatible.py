from __future__ import annotations

import hashlib
import json
import logging
import time
from typing import TYPE_CHECKING, Callable, ClassVar, NamedTuple, Optional, Sequence, TypeAlias, cast
from urllib.parse import urlparse

if TYPE_CHECKING:
    from typing import Protocol

    import openai as _openai_mod
    from openai.types.chat import ChatCompletion as _ChatCompletion
    from openai.types.file_purpose import FilePurpose as _FilePurpose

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
    OPENAI_COMPATIBLE_NONE_BODY,
    OPENAI_NONE_FALLBACK_EFFORT,
    OPENAI_REASONING_EFFORTS,
)
from services.llm_clients.uploads import CallUploads
from services.llm_log_service import LlmLogService
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    is_token_limit_message,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)

_APP_URL = "https://chalie.ai"
_APP_TITLE = "Chalie"

_UNAUTHENTICATED_PLACEHOLDER_KEY = "EMPTY"

_COMPLETION_USAGE: TypeAlias = "_openai_mod.types.CompletionUsage"


class VideoUpload(NamedTuple):
    purpose: str
    scheme: str
    inline_path: str


def _as_dict(entry: object) -> dict[str, object]:
    if isinstance(entry, dict):
        return dict(entry)
    data: dict[str, object] = {}
    dump = getattr(entry, 'model_dump', None)
    if callable(dump):
        try:
            dumped = dump()
        except Exception:  # noqa: BLE001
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


def _openai_assistant_message(msg: "_Msg") -> "_Msg":
    return {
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
    }


def _openai_image_parts(
    msg: "_Msg",
    images: "list[_Msg]",
    video_block: Callable[["_Msg"], "_Msg"],
) -> "list[_Msg]":
    parts: "list[_Msg]" = []
    if msg.get('content'):
        parts.append({"type": "text", "text": msg['content']})
    for img in images:
        if media.is_video(img):
            parts.append(video_block(img))
        else:
            parts.append({
                "type": "image_url",
                "image_url": {"url": f"data:{img['mime_type']};base64,{img['data']}"},
            })
    return parts


def _openai_convert_message(
    msg: "_Msg",
    video_block: Callable[["_Msg"], "_Msg"],
) -> "_Msg":
    native = native_message(msg, 'openai')
    if native is not None:
        return native
    if msg['role'] == 'assistant' and msg.get('tool_calls'):
        return _openai_assistant_message(msg)
    if msg['role'] == 'tool':
        return {
            "role": "tool",
            "tool_call_id": msg['tool_call_id'],
            "content": msg.get('content', ''),
        }
    images = cast("list[_Msg]", msg.get('images') or [])
    if images:
        return {"role": msg['role'], "content": _openai_image_parts(msg, images, video_block)}
    return without_native(msg)


def _openai_convert_messages(
    messages: "list[_Msg]",
    video_block: Callable[["_Msg"], "_Msg"],
) -> "list[_Msg]":
    return [_openai_convert_message(msg, video_block) for msg in messages]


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


def stable_conversation_key(model: str, system: str) -> str:
    return hashlib.sha256(f"{model}\n{system}".encode()).hexdigest()[:32]


class OpenAICompatibleClient(ProviderClient):

    CONTENT_FIELD_LABEL: ClassVar[str] = "choices[].message.content"

    PLATFORM: ClassVar[str] = 'openai_compatible'

    LABEL: ClassVar[str] = 'OpenAI-compatible (custom host)'
    GROUP: ClassVar[str] = 'other'
    DESCRIPTION: ClassVar[str] = 'Any OpenAI-style server'
    DEFAULT_BASE_URL: ClassVar[str] = ''
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = ()

    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = True

    SENDS_THINKING_EXTRA_BODY: ClassVar[bool] = True

    NO_CACHE_BODY: ClassVar[dict[str, object]] = {}

    OUTPUT_CAP_FIELD: ClassVar[str] = 'max_tokens'

    LOWERS_OUTPUT_CAP_TO_FIT: ClassVar[bool] = False

    DROPPED_MESSAGE_FIELDS: ClassVar[tuple[str, ...]] = ()

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = OPENAI_REASONING_EFFORTS

    VIDEO_UPLOAD: ClassVar[VideoUpload | None] = None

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

    WINDOW_FROM_FETCH_MODELS: ClassVar[bool] = False

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        return fetch_openai_compatible_models(
            host or cls.DEFAULT_BASE_URL, api_key, window_fields=cls.WINDOW_FIELDS,
        )

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model', ''))
        self.platform: str = cast(str, config.get('platform', self.PLATFORM))
        self._abort = SocketAbort()
        self._uploads = CallUploads(config)

    def abort(self) -> None:
        self._abort.abort()

    def delete_upload(self, file_id: str) -> None:
        with self._get_client() as client:
            client.files.delete(file_id)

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
            'http_client': DefaultHttpxClient(timeout=None, event_hooks=self._abort.hooks()),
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
        effort = effort_for(self.MODELS_DEV_PROVIDER, self.model, level) or self.REASONING_EFFORTS.get(level)
        if effort:
            logger.info(
                "[THINKING] native flag passed: provider=%s mode=%s native=%s model=%s",
                self.PLATFORM, level.value, effort, self.model,
            )
        return effort

    def _video_block(self, img: "_Msg") -> "_Msg":
        upload = self.VIDEO_UPLOAD
        host = str(self._config.get('host') or self.DEFAULT_BASE_URL)
        if upload is None or urlparse(host).path.startswith(upload.inline_path):
            url = media.video_data_url(img)
        else:
            url = self._upload_video(img, upload)
        return {"type": "video_url", "video_url": {"url": url}}

    def _upload_video(self, img: "_Msg", upload: VideoUpload) -> str:
        import openai as openai_mod  # noqa: PLC0415

        name, video = media.video_file(img)
        try:
            with self._get_client() as client:
                uploaded = client.files.create(
                    file=(name, video, cast(str, img['mime_type'])),
                    purpose=cast("_FilePurpose", upload.purpose),
                )
        except openai_mod.APIError as exc:
            raise self._map_provider_error(exc) from exc
        self._uploads.add(uploaded.id)
        return f"{upload.scheme}://{uploaded.id}"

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
    def _without_thinking_keys(create_kwargs: dict[str, object]) -> dict[str, object]:
        fallback = {k: v for k, v in create_kwargs.items() if k not in ('reasoning_effort', 'extra_body')}
        extra_body = create_kwargs.get('extra_body')
        if isinstance(extra_body, dict):
            remaining = {
                k: v for k, v in cast('dict[str, object]', extra_body).items()
                if k not in OPENAI_COMPATIBLE_NONE_BODY
            }
            if remaining:
                fallback['extra_body'] = remaining
        return fallback

    def _create_callable(self, client: "_openai_mod.OpenAI") -> "Callable[..., object]":
        return cast("Callable[..., object]", client.chat.completions.create)

    def _rate_limit_provider(self) -> str:
        return 'openai'

    @staticmethod
    def _effort_of(create_kwargs: dict[str, object]) -> object | None:
        return create_kwargs.get('reasoning_effort')

    @staticmethod
    def _with_effort(create_kwargs: dict[str, object], effort: object) -> dict[str, object]:
        create_kwargs['reasoning_effort'] = effort
        return create_kwargs

    @staticmethod
    def _thinking_rejected(exc: BaseException, create_kwargs: dict[str, object]) -> bool:
        from services.llm_service import _is_thinking_rejection  # noqa: PLC0415
        return _is_thinking_rejection(exc, create_kwargs)

    def _extra_create_kwargs(self, system: str) -> dict[str, object]:
        return {}

    def _map_provider_error(self, exc: BaseException) -> ProviderResponseError:
        import openai as openai_mod  # noqa: PLC0415

        if isinstance(exc, openai_mod.RateLimitError):
            return RateLimitError(
                str(exc), provider=self._rate_limit_provider(), retry_after_s=retry_after_from_exc(exc),
            )
        return ProviderResponseError(
            str(exc), response_code=getattr(exc, 'status_code', 0), provider=self.PLATFORM,
            retry_after_s=retry_after_from_exc(exc),
        )

    def _invoke_create(self, client: "_openai_mod.OpenAI", create_kwargs: dict[str, object]) -> object:
        import openai as openai_mod  # noqa: PLC0415
        create = self._create_callable(client)
        try:
            return create(**create_kwargs)
        except openai_mod.RateLimitError as exc:
            raise self._map_provider_error(exc) from exc
        except (openai_mod.BadRequestError, openai_mod.APIError) as exc:
            err_body = getattr(exc, 'body', None) or {}
            err_code = (err_body.get('error') or {}).get('code', '') if isinstance(err_body, dict) else ''
            if (
                err_code == 'context_length_exceeded'
                or 'context_length_exceeded' in str(exc).lower()
                or is_token_limit_message(str(exc))
            ):
                raise ContextLimit(
                    f"Provider rejected payload (context length): {exc}",
                    provider=cast(str, self._config.get('platform') or 'openai'),
                    model=self.model,
                ) from exc
            if self._thinking_rejected(exc, create_kwargs):
                effort = self._effort_of(create_kwargs)
                fallback = self._without_thinking_keys(create_kwargs)
                if effort == 'none':
                    logger.info(
                        "[THINKING] native flag %r rejected by provider=%s model=%s — retried with minimal",
                        effort, self.PLATFORM, self.model,
                    )
                    fallback = self._with_effort(fallback, OPENAI_NONE_FALLBACK_EFFORT)
                else:
                    logger.warning(
                        "[THINKING] native flag %r rejected by provider=%s model=%s — "
                        "retried without, so this call ran at the vendor default",
                        effort, self.PLATFORM, self.model,
                    )
                return self._invoke_create(client, fallback)
            raise self._map_provider_error(exc) from exc

    def _models_entry(self, client: "_openai_mod.OpenAI") -> object | None:
        return _select_models_entry(list(client.models.list()), self.model)

    def _max_output(self, client: "_openai_mod.OpenAI") -> int | None:
        return _positive_int(self._config.get('context_window')) if self.LOWERS_OUTPUT_CAP_TO_FIT else None

    def _build_create_kwargs(self, dto: ProviderApiRequest) -> dict[str, object]:
        api_messages = [
            {key: value for key, value in message.items() if key not in self.DROPPED_MESSAGE_FIELDS}
            for message in _openai_convert_messages(dto.messages, self._video_block)
        ]
        create_kwargs: dict[str, object] = {
            'model': self.model,
            'messages': [{"role": "system", "content": dto.system}] + api_messages,
        }
        if dto.tools:
            create_kwargs['tools'] = self._build_openai_tools(dto.tools)

        effort = self._thinking_native(dto.thinking_mode)
        extra_body: dict[str, object] = {}
        if effort:
            create_kwargs['reasoning_effort'] = effort
            if self.SENDS_THINKING_EXTRA_BODY and dto.thinking_mode is ThinkingLevel.NONE:
                extra_body.update(OPENAI_COMPATIBLE_NONE_BODY)
        if not dto.cache_prefix:
            extra_body.update(self.NO_CACHE_BODY)
        if extra_body:
            create_kwargs['extra_body'] = extra_body
        create_kwargs.update(self._extra_create_kwargs(dto.system))
        return create_kwargs

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        from services.llm_service import _strip_think_blocks  # noqa: PLC0415

        start = time.time()

        with self._uploads:
            create_kwargs = self._build_create_kwargs(dto)
            with self._get_client() as client:
                max_output = dto.max_tokens or self._max_output(client)
                if max_output is not None:
                    create_kwargs[self.OUTPUT_CAP_FIELD] = max_output
                response = cast("_ChatCompletion", self._invoke_create(client, create_kwargs))
        latency_ms = int((time.time() - start) * 1000)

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
        if tokens_cache_read is None:
            _flat_cached = getattr(response.usage, 'cached_tokens', None)
            if isinstance(_flat_cached, int):
                tokens_cache_read = _flat_cached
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
        if self.WINDOW_FROM_FETCH_MODELS:
            return self._window_from_fetch_models()
        if not self.WINDOW_FIELDS:
            return None
        try:
            with self._get_client() as client:
                entry = self._models_entry(client)
        except Exception as exc:
            logger.warning(
                "[%s] /models unavailable for window detection on model=%s: %s",
                type(self).__name__, self.model, exc,
            )
            return None

        return self._window_from_models_entry(entry) if entry is not None else None

    def _window_from_fetch_models(self) -> int | None:
        try:
            models, error = self.fetch_models(
                cast(str, self._config.get('host') or ''), self._api_key(),
            )
        except Exception as exc:
            models, error = None, str(exc)
        if models is None:
            logger.warning(
                "[%s] /models unavailable for window detection on model=%s: %s",
                type(self).__name__, self.model, error,
            )
            return None

        slug = self.model.strip().lower()
        for entry in models:
            if cast(str, entry['id']).strip().lower() == slug:
                return _positive_int(entry.get('context_window'))
        return None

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
                    **self._extra_create_kwargs(''),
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
        ), user_id=None)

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
