"""
Gemini thin client — transforms ProviderApiRequest → Google Gemini API.

Native size-rejection signal — VERIFIED (google-genai 1.65.0):
  The google.genai SDK raises ClientError (a subclass of APIError) for all
  4xx responses, and ServerError for all 5xx responses.  There is no
  dedicated "token limit exceeded" exception subclass.

  HTTP codes relevant to Chalie:
    400 → ClientError; exc.code == 400; exc.status == 'INVALID_ARGUMENT'
    429 → ClientError; exc.code == 429; exc.status == 'RESOURCE_EXHAUSTED'
    500/503 → ServerError; exc.code == 500 or 503

  Token-limit rejections arrive as HTTP 400 with status 'INVALID_ARGUMENT'.
  The same HTTP 400 / INVALID_ARGUMENT status covers many unrelated error
  causes (wrong parameter type, unsupported region, etc.), so a bare
  ``exc.code == 400`` check would over-trigger.  The most reliable
  discriminator is ``exc.code == 400 AND exc.status == 'INVALID_ARGUMENT'
  AND is_token_limit_message(exc.message)`` (services.provider_api).

  Residual gap: Gemini may produce a token-limit 400 with a message phrasing
  not in TOKEN_LIMIT_STRINGS.  If the string-match misses, the exception
  falls through to the bare ``raise`` and propagates to the MessageProcessor,
  which resends — the turn dies without compaction only after retries exhaust.
  This is an improvement over the old GeminiService which had NO token-limit
  catch at all (confirmed: git show 88421fc0^:backend/services/llm_service.py
  shows no size-rejection handler in GeminiService.send_messages).
  The logger.warning on mismatch (see _generate_with_fallback) surfaces misses
  in production logs so the strings can be extended.

  Note: the old _generate_with_fallback checked ``'ResourceExhausted' in ename``
  for rate limits, but the SDK raises ``ClientError`` (not a class named
  ``ResourceExhausted``); ``'429' in str(exc)`` is the reliable catch and is kept.

Depends on: services.provider_api (contract), services.llm_service
(_app_user_agent, _resolve_api_key).
Consumed by: services.llm_clients.factory (platform dispatch).
"""

from __future__ import annotations

import logging
import time
from typing import TYPE_CHECKING, ClassVar, Optional, cast
from uuid import uuid4

import httpx

if TYPE_CHECKING:
    from typing import Protocol, TypedDict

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
from exceptions import (
    ContextLimit,
    ProviderResponseError,
    RateLimitError,
)
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import GEMINI_NONE_FALLBACK_BUDGET, GEMINI_THINKING_BUDGETS
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    is_token_limit_message,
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
    img = msg.get('image')
    if img:
        parts.append({
            "inline_data": {"mime_type": cast(dict[str, object], img)['mime_type'], "data": cast(dict[str, object], img)['data']},
        })
    return {"role": role, "parts": parts}


def _gemini_convert_messages(messages: list[dict[str, object]]) -> list[dict[str, object]]:
    """Convert normalised messages to Gemini content format."""
    result: list[dict[str, object]] = []
    for index, msg in enumerate(messages):
        role = "model" if msg['role'] == 'assistant' else cast(str, msg['role'])
        native = native_message(msg, 'gemini')
        if native is not None:
            result.append(native)
        elif msg['role'] == 'tool':
            # Gemini wants every call of one model turn answered in one user
            # turn, one function_response part per call.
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
    """Append text or a tool-call dict from a single Gemini response part.

    Parts flagged thought=True are collected into thinking_parts and do NOT
    leak into the visible text or get treated as function calls.
    """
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
    """The candidate's parts as received, thought signatures included — Gemini
    needs them back beside the calls they came with. Raw bytes are kept:
    the request side validates these dicts straight into ``types.Part``."""
    if not response.candidates:
        return None
    return {
        "role": "model",
        "parts": [
            part.model_dump(exclude_none=True)
            for part in cast("_Content", response.candidates[0].content).parts or []
        ],
    }


class GeminiClient(ProviderClient):
    """Google Gemini API thin client."""

    CONTENT_FIELD_LABEL: ClassVar[str] = "candidates[].content.parts[].text"

    PLATFORM: ClassVar[str] = 'gemini'
    LABEL: ClassVar[str] = 'Google Gemini'
    DEFAULT_BASE_URL: ClassVar[str] = ''   # the SDK already points at Google
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = False

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        """Google publishes the list against the key; there is no host to give."""
        from services.provider_probe import fetch_gemini_models  # noqa: PLC0415
        return fetch_gemini_models(api_key)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model', 'gemini-2.5-flash'))
        self._format: str = cast(str, config.get('format', 'text'))
        self._abort = SocketAbort()

    def abort(self) -> None:
        """End this client's in-flight call from another thread."""
        self._abort.abort()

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

    def _thinking_native(self, genai: "_Genai", level: ThinkingLevel, cfg: "_GenCfg") -> None:
        """Inject thinking_config into cfg.

        LOW sends a ThinkingConfig with include_thoughts=True (no budget),
        so the provider returns thought-summary parts we can capture.
        NONE/MEDIUM/HIGH/MAX send a ThinkingConfig with a thinking_budget;
        every level that actually thinks (budget > 0) also requests the
        thought summaries.
        """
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
                        parameters=t.get('input_schema'),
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

    def _classify_and_raise(self, exc: Exception, gen_cfg: "_GenCfg") -> tuple[bool, Optional[int]]:
        """Map a google-genai exception to a provider error, or signal thinking-fallback.

        Returns ``(True, budget)`` when the caller should perform the thinking-retry:
        ``budget`` is the fallback budget to retry with (``None`` means strip
        thinking_config). Raises a provider error for every other classified error;
        unclassified errors return ``(False, None)`` so the caller re-raises.
        """
        exc_code = getattr(exc, 'code', None)
        exc_status = getattr(exc, 'status', None) or ''
        exc_str = str(exc).lower()

        # HTTP 429 — rate limit.
        # SDK raises ClientError with code=429, status='RESOURCE_EXHAUSTED'.
        # Kept '429' in str(exc) as belt-and-suspenders for SDK version drift.
        if exc_code == 429 or exc_status == 'RESOURCE_EXHAUSTED' or '429' in str(exc):
            raise RateLimitError(str(exc), provider='gemini') from exc

        # HTTP 5xx — transient server error.
        if exc_code is not None and exc_code >= 500:
            raise ProviderResponseError(
                f"Gemini server error: {exc}", response_code=exc_code, provider='gemini',
            ) from exc

        # HTTP 400 / INVALID_ARGUMENT — may be a token-limit rejection.
        # Primary: structured code + status confirms this is a 400 INVALID_ARGUMENT.
        # Secondary: message string narrows to size-related errors; a bare
        # code==400 check would over-trigger (covers wrong params, regions, etc.).
        # If the string-match misses, log a WARNING so the set can be extended.
        if exc_code == 400 and exc_status == 'INVALID_ARGUMENT':
            if is_token_limit_message(getattr(exc, 'message', None)):
                raise ContextLimit(
                    f"Gemini rejected payload (token limit): {exc}",
                    provider='gemini',
                ) from exc
            logger.warning(
                "[GeminiClient] 400 INVALID_ARGUMENT not matched as token-limit "
                "(msg=%r); propagating. Add matching string to TOKEN_LIMIT_STRINGS "
                "if this is a size rejection.",
                getattr(exc, 'message', str(exc))[:200],
            )
            raise ProviderResponseError(
                f"Gemini 400 INVALID_ARGUMENT: {exc}", response_code=400, provider='gemini',
            ) from exc

        # Thinking fallback: ladder based on the budget that was rejected.
        if 'thinking_config' in gen_cfg and (
            'thinking' in exc_str or 'unsupported' in exc_str
        ):
            # thinking_config holds a genai.types.ThinkingConfig model, not a dict.
            budget = int(getattr(gen_cfg['thinking_config'], 'thinking_budget', 0) or 0)
            logger.info(
                "[THINKING] native flag rejected by provider=gemini model=%s budget=%d",
                self.model, budget,
            )
            if budget == 0:
                # Some Gemini models cannot disable thinking; retry with their floor.
                return True, GEMINI_NONE_FALLBACK_BUDGET
            return True, None
        return False, None

    def _generate_with_fallback(self, client: "_GenaiClient", genai: "_Genai", contents: object, gen_cfg: "_GenCfg") -> object:
        """Execute generate_content, handling errors and thinking fallback.

        Error discrimination is based on the structured fields of
        google.genai.errors.ClientError / ServerError (verified, google-genai
        1.65.0): exc.code is the HTTP status int; exc.status is the gRPC
        status string.  String-matching on exc.message is used only as a
        secondary discriminator for token-limit errors because HTTP 400 /
        INVALID_ARGUMENT covers many unrelated causes.
        """
        try:
            return client.models.generate_content(
                model=self.model,
                contents=contents,
                config=genai.types.GenerateContentConfig(**gen_cfg),
            )
        except Exception as exc:
            do_retry, retry_budget = self._classify_and_raise(exc, gen_cfg)
            if not do_retry:
                raise
            if retry_budget is not None:
                retry_cfg = dict(gen_cfg)
                retry_cfg['thinking_config'] = genai.types.ThinkingConfig(
                    thinking_budget=retry_budget, include_thoughts=True,
                )
                logger.info(
                    "[THINKING] provider=gemini model=%s — retried with budget=%d",
                    self.model, retry_budget,
                )
                try:
                    return client.models.generate_content(
                        model=self.model,
                        contents=contents,
                        config=genai.types.GenerateContentConfig(**retry_cfg),
                    )
                except Exception as retry_exc:
                    retry_str = str(retry_exc).lower()
                    if 'thinking' not in retry_str and 'unsupported' not in retry_str:
                        raise
                    logger.info(
                        "[THINKING] floor budget rejected by provider=gemini model=%s — retried without",
                        self.model,
                    )
            fallback = {k: v for k, v in gen_cfg.items() if k != 'thinking_config'}
            return client.models.generate_content(
                model=self.model,
                contents=contents,
                config=genai.types.GenerateContentConfig(**fallback),
            )

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        """Transform DTO → Gemini generate_content API → ProviderApiResponse."""
        genai = self._get_sdk()
        start = time.time()

        contents = _gemini_convert_messages(dto.messages)
        gen_cfg = self._build_gen_config(genai, dto.system, dto.tools, dto.thinking_mode, dto.resolve_max_tokens())

        with httpx.Client(timeout=None, event_hooks=self._abort.hooks()) as http:
            response = self._generate_with_fallback(self._get_client(genai, http), genai, contents, gen_cfg)
        latency_ms = int((time.time() - start) * 1000)
        text, tool_calls, finish_reason, thinking_block = self._parse_response(cast("_GenResponse", response))

        if not text and not tool_calls:
            raise ProviderResponseError(
                f"Empty Gemini response (finish_reason={finish_reason})",
                response_code=200, provider='gemini',
            )

        usage = getattr(response, 'usage_metadata', None)
        prompt_tokens = getattr(usage, 'prompt_token_count', None) if usage else None
        tokens_output = getattr(usage, 'candidates_token_count', None) if usage else None
        tokens_thinking = getattr(usage, 'thoughts_token_count', None) if usage else None
        # Gemini reports cached_content_token_count on usage_metadata when
        # a prompt cache hit occurred; absent otherwise. prompt_token_count
        # includes it, and the response contract keeps the two disjoint.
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
        """Query the Gemini API for the model's input token limit, cached.

        The SDK answering is the liveness proof: a model it describes without an
        ``input_token_limit`` still yields a family-based default, because an
        unmeasured provider raises on every turn.

        Returns None only when the SDK call itself fails — a transient outage
        must not stamp a fabricated window onto the row.
        """
        if hasattr(self, '_cached_context_limit'):
            return self._cached_context_limit
        try:
            genai = self._get_sdk()
            from services.llm_service import _resolve_api_key  # noqa: PLC0415
            client = genai.Client(api_key=_resolve_api_key(self._config))
            model_info = client.models.get(model=self.model)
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
