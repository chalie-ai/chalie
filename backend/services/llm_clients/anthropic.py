from __future__ import annotations

import logging
import time
from collections.abc import Sequence
from typing import TYPE_CHECKING, Callable, ClassVar, NoReturn, Optional, cast

if TYPE_CHECKING:
    from typing import Protocol

    import anthropic as _anthropic_mod

    _Msg = dict[str, object]

    class _Block(Protocol):
        id: object
        name: object
        input: object
        text: str

from configs.enums.thinking_level import ThinkingLevel
from contracts.provider_client import ProviderClient
from exceptions import (
    ContextLimit,
    ProviderResponseError,
    RateLimitError,
)
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.model_efforts import effort_for
from services.llm_clients.retry_after import retry_after_from_exc
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import (
    ANTHROPIC_ADAPTIVE_THINKING,
    ANTHROPIC_BETWEEN_TOOLS_THINKING,
    ANTHROPIC_BLOCK_BINDING,
    ANTHROPIC_EFFORTS,
    ANTHROPIC_NONE_THINKING,
    ANTHROPIC_THINKING_BUDGETS,
    ANTHROPIC_THINKING_BINDING_BETA,
)
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    is_token_limit_message,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)


def _assistant_tool_block(msg: "_Msg") -> "_Msg":
    content: "list[_Msg]" = []
    text = msg.get('content', '')
    if text:
        content.append({"type": "text", "text": text})
    for tc in cast("list[_Msg]", msg['tool_calls']):
        content.append({
            "type": "tool_use",
            "id": tc['id'],
            "name": tc['name'],
            "input": tc['input'],
        })
    return {"role": "assistant", "content": content}


def _image_block(msg: "_Msg") -> "_Msg":
    blocks: "list[_Msg]" = []
    if msg.get('content'):
        blocks.append({"type": "text", "text": msg['content']})
    for img in cast("list[_Msg]", msg.get('images') or []):
        blocks.append({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": img['mime_type'],
                "data": img['data'],
            },
        })
    return {"role": msg['role'], "content": blocks}


def _anthropic_convert_messages(
    messages: "list[_Msg]", platform: str = 'anthropic',
) -> "list[_Msg]":
    result: "list[_Msg]" = []
    i = 0
    while i < len(messages):
        msg = messages[i]
        native = native_message(msg, platform)
        if native is not None:
            result.append(native)
        elif msg['role'] == 'assistant' and msg.get('tool_calls'):
            result.append(_assistant_tool_block(msg))
        elif msg['role'] == 'tool':
            tool_results: "list[_Msg]" = []
            while i < len(messages) and messages[i]['role'] == 'tool':
                tm = messages[i]
                tool_results.append({
                    "type": "tool_result",
                    "tool_use_id": tm['tool_call_id'],
                    "content": tm.get('content', ''),
                })
                i += 1
            result.append({"role": "user", "content": tool_results})
            continue
        elif msg.get('images'):
            result.append(_image_block(msg))
        else:
            result.append(without_native(msg))
        i += 1
    return result


def _cache_last_block(messages: "list[_Msg]") -> "list[_Msg]":
    if not messages:
        return messages
    last = messages[-1]
    content = last['content']
    blocks: "list[_Msg]" = (
        [{"type": "text", "text": content}] if isinstance(content, str) else list(cast("list[_Msg]", content))
    )
    blocks[-1] = {**blocks[-1], "cache_control": {"type": "ephemeral"}}
    return [*messages[:-1], {**last, "content": blocks}]


_CLAUDE_FAMILIES = ('opus', 'sonnet', 'haiku', 'fable', 'mythos')


def _thinking_shape(model: str) -> tuple[str, str, bool]:
    family = next((f for f in _CLAUDE_FAMILIES if model.startswith('claude-' + f)), '')
    nums: list[int] = []
    for part in model.split('-')[1:]:
        if part.isdigit():
            if len(part) == 8:
                break
            nums.append(int(part))
        elif part in _CLAUDE_FAMILIES:
            family = family or part
        else:
            break
    version = (nums[0] if nums else 0, nums[1] if len(nums) > 1 else 0)
    if nums and version < (4, 6) and family not in ('fable', 'mythos'):
        return 'budget', 'disabled', False
    if family in ('fable', 'mythos') or (family == 'opus' and version >= (5, 5)):
        none_mode = 'adaptive_low'
    elif family == 'sonnet' and version >= (5, 5):
        none_mode = 'between_tools'
    else:
        none_mode = 'disabled'
    binding = (family in ('fable', 'mythos') and version >= (5, 1)) or version >= (5, 5)
    return 'adaptive', none_mode, binding


def _adaptive_thinking(binding: bool) -> dict[str, object]:
    thinking = dict(ANTHROPIC_ADAPTIVE_THINKING)
    if binding:
        thinking['block_binding'] = dict(ANTHROPIC_BLOCK_BINDING)
    return thinking


def _native_message(response: "_anthropic_mod.types.Message") -> "_Msg":
    return {"role": "assistant", "content": [block.to_dict() for block in response.content]}


def _parse_content_blocks(content: Sequence[object]) -> tuple[str, Optional[list[dict[str, object]]], Optional[str]]:
    text_parts: list[str] = []
    tool_calls: list[dict[str, object]] = []
    thinking_block: Optional[str] = None
    for block in (content or []):
        block_type = getattr(block, 'type', None)
        if block_type == 'tool_use':
            tool_calls.append({'id': cast("_Block", block).id, 'name': cast("_Block", block).name, 'input': cast("_Block", block).input})
        elif block_type == 'thinking':
            thinking_block = getattr(block, 'thinking', None)
            logger.debug("[AnthropicClient] thinking block present")
        elif hasattr(block, 'text') and cast("_Block", block).text:
            text_parts.append(cast("_Block", block).text)
    return '\n'.join(text_parts), tool_calls or None, thinking_block


class AnthropicClient(ProviderClient):
    """Anthropic Claude API thin client."""

    CONTENT_FIELD_LABEL: ClassVar[str] = "content[].text"

    PLATFORM: ClassVar[str] = 'anthropic'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'anthropic'
    LABEL: ClassVar[str] = 'Anthropic'
    GROUP: ClassVar[str] = 'frontier'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = ''
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = ()
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = False

    _REPORTED_MAX_OUTPUT: ClassVar[dict[tuple[object, str], int]] = {}

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_anthropic_models  # noqa: PLC0415
        return fetch_anthropic_models(api_key)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model', 'claude-haiku-4-5-20251001'))
        self._abort = SocketAbort()

    def abort(self) -> None:
        self._abort.abort()

    def _get_client(self) -> "_anthropic_mod.Anthropic":
        import anthropic
        from services.llm_service import _resolve_api_key, _app_user_agent  # noqa: PLC0415
        host = self._config.get('host')
        return anthropic.Anthropic(
            api_key=_resolve_api_key(self._config),
            base_url=host if isinstance(host, str) and host else None,
            timeout=None,
            max_retries=0,
            http_client=anthropic.DefaultHttpxClient(timeout=None, event_hooks=self._abort.hooks()),
            default_headers={"User-Agent": _app_user_agent()},
        )

    def _max_output(self, client: "_anthropic_mod.Anthropic") -> int | None:
        import anthropic  # noqa: PLC0415
        key = (self._config.get('host'), self.model)
        cached = self._REPORTED_MAX_OUTPUT.get(key)
        if cached is not None:
            return cached
        try:
            info = client.models.retrieve(self.model)
        except anthropic.NotFoundError:
            return None
        except anthropic.APIError as exc:
            self._raise_mapped(exc)
        if info.max_tokens is not None:
            self._REPORTED_MAX_OUTPUT[key] = info.max_tokens
        return info.max_tokens

    def _thinking_native(self, level: ThinkingLevel, max_tokens: int | None) -> dict[str, object]:
        shape, none_mode, binding = _thinking_shape(self.model)
        if shape == 'budget':
            if level == ThinkingLevel.NONE:
                logger.info(
                    "[THINKING] native flag passed: provider=anthropic mode=none model=%s",
                    self.model,
                )
                return {'thinking': ANTHROPIC_NONE_THINKING}
            if level == ThinkingLevel.MAX:
                budget = (
                    max_tokens - 1
                    if max_tokens is not None
                    else ANTHROPIC_THINKING_BUDGETS[ThinkingLevel.HIGH]
                )
                logger.info(
                    "[THINKING] native flag passed: provider=anthropic mode=max model=%s budget=%d",
                    self.model, budget,
                )
                return {'thinking': {'type': 'enabled', 'budget_tokens': budget}}
            if level in ANTHROPIC_THINKING_BUDGETS:
                budget = ANTHROPIC_THINKING_BUDGETS[level]
                logger.info(
                    "[THINKING] native flag passed: provider=anthropic mode=%s model=%s",
                    level.value, self.model,
                )
                return {'thinking': {'type': 'enabled', 'budget_tokens': budget}}
            return {}
        if level == ThinkingLevel.NONE and none_mode == 'adaptive_low':
            logger.info(
                "[THINKING] native flag passed: provider=anthropic mode=none model=%s floor=low",
                self.model,
            )
            return {
                'thinking': _adaptive_thinking(binding),
                'output_config': {'effort': ANTHROPIC_EFFORTS[ThinkingLevel.LOW]},
            }
        if level == ThinkingLevel.NONE:
            if none_mode == 'between_tools':
                logger.info(
                    "[THINKING] native flag passed: provider=anthropic mode=none model=%s between-tools",
                    self.model,
                )
                return {'thinking': dict(ANTHROPIC_BETWEEN_TOOLS_THINKING)}
            logger.info(
                "[THINKING] native flag passed: provider=anthropic mode=none model=%s",
                self.model,
            )
            return {'thinking': dict(ANTHROPIC_NONE_THINKING)}
        effort = effort_for(self.MODELS_DEV_PROVIDER, self.model, level) or ANTHROPIC_EFFORTS[level]
        logger.info(
            "[THINKING] native flag passed: provider=anthropic mode=%s model=%s effort=%s",
            level.value, self.model, effort,
        )
        return {
            'thinking': _adaptive_thinking(binding),
            'output_config': {'effort': effort},
        }

    def _invoke_create(
        self,
        client: "_anthropic_mod.Anthropic",
        create_kwargs: dict[str, object],
        level: ThinkingLevel,
    ) -> "_anthropic_mod.types.Message":
        import anthropic  # noqa: PLC0415
        thinking = create_kwargs.get('thinking')
        use_beta = (
            isinstance(thinking, dict)
            and thinking.get('type') == 'adaptive'
            and 'block_binding' in thinking
        )
        create = client.beta.messages.create if use_beta else client.messages.create
        try:
            if use_beta:
                return cast(
                    "Callable[..., _anthropic_mod.types.Message]",
                    create,
                )(**create_kwargs, betas=[ANTHROPIC_THINKING_BINDING_BETA])
            return cast("Callable[..., _anthropic_mod.types.Message]", create)(**create_kwargs)
        except anthropic.RateLimitError as exc:
            raise RateLimitError(
                str(exc), provider=self.PLATFORM, retry_after_s=retry_after_from_exc(exc),
            ) from exc
        except (anthropic.BadRequestError, anthropic.APIError) as exc:
            status = getattr(exc, 'status_code', None)
            if status == 413:
                raise ContextLimit(
                    f"Anthropic rejected payload (HTTP 413): {exc}",
                    provider=self.PLATFORM,
                ) from exc
            if status == 400 and is_token_limit_message(str(exc)):
                raise ContextLimit(
                    f"Anthropic rejected prompt size (HTTP 400): {exc}",
                    provider=self.PLATFORM,
                ) from exc
            error = str(exc).lower()
            sent = 'thinking' in create_kwargs or 'output_config' in create_kwargs
            if sent and any(term in error for term in ('thinking', 'effort', 'output_config')):
                logger.info(
                    "[THINKING] native flag rejected by provider=anthropic model=%s — retried without",
                    self.model,
                )
                stripped = {k: v for k, v in create_kwargs.items() if k not in ('thinking', 'output_config')}
                if level == ThinkingLevel.NONE and _thinking_shape(self.model)[1] == 'adaptive_low':
                    stripped['output_config'] = {'effort': ANTHROPIC_EFFORTS[ThinkingLevel.LOW]}
                try:
                    return cast(
                        "Callable[..., _anthropic_mod.types.Message]",
                        client.messages.create,
                    )(**stripped)
                except (anthropic.BadRequestError, anthropic.APIError) as retry_exc:
                    self._raise_mapped(retry_exc)
            raise ProviderResponseError(
                str(exc), response_code=status or 0, provider=self.PLATFORM,
                retry_after_s=retry_after_from_exc(exc),
            ) from exc

    def _raise_mapped(self, exc: Exception) -> NoReturn:
        import anthropic  # noqa: PLC0415
        if isinstance(exc, anthropic.RateLimitError):
            raise RateLimitError(
                str(exc), provider=self.PLATFORM, retry_after_s=retry_after_from_exc(exc),
            ) from exc
        status = getattr(exc, 'status_code', None)
        if status == 413:
            raise ContextLimit(
                f"Anthropic rejected payload (HTTP 413): {exc}",
                provider=self.PLATFORM,
            ) from exc
        if status == 400 and is_token_limit_message(str(exc)):
            raise ContextLimit(
                f"Anthropic rejected prompt size (HTTP 400): {exc}",
                provider=self.PLATFORM,
            ) from exc
        raise ProviderResponseError(
            str(exc), response_code=status or 0, provider=self.PLATFORM,
            retry_after_s=retry_after_from_exc(exc),
        ) from exc

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        import anthropic  # noqa: PLC0415

        start = time.time()

        system = (
            [{"type": "text", "text": dto.system, "cache_control": {"type": "ephemeral"}}]
            if dto.cache_prefix
            else dto.system
        )

        messages = _anthropic_convert_messages(dto.messages, self.PLATFORM)

        with self._get_client() as client:
            max_out = dto.max_tokens if dto.max_tokens is not None else self._max_output(client)
            create_kwargs: dict[str, object] = {
                'model': self.model,
                'max_tokens': max_out if max_out is not None else anthropic.omit,
                'system': system,
                'messages': _cache_last_block(messages) if dto.cache_prefix else messages,
                **({'tools': dto.tools} if dto.tools else {}),
                **self._thinking_native(dto.thinking_mode, max_out),
            }
            response = self._invoke_create(client, create_kwargs, dto.thinking_mode)
        latency_ms = int((time.time() - start) * 1000)
        text, tool_calls, thinking_block = _parse_content_blocks(response.content)
        stop_reason = response.stop_reason

        logger.info(
            "[AnthropicClient] model=%s tokens=%d+%d latency=%dms stop=%s%s",
            response.model,
            response.usage.input_tokens,
            response.usage.output_tokens,
            latency_ms,
            stop_reason,
            f" tools={len(tool_calls)}" if tool_calls else "",
        )

        return ProviderApiResponse(
            text=text,
            model=response.model,
            provider=self.PLATFORM,
            tokens_input=response.usage.input_tokens,
            tokens_output=response.usage.output_tokens,
            tokens_cache_read=getattr(response.usage, 'cache_read_input_tokens', None),
            tokens_cache_create=getattr(response.usage, 'cache_creation_input_tokens', None),
            latency_ms=latency_ms,
            tool_calls=tool_calls,
            stop_reason=stop_reason,
            thinking_block=thinking_block,
            response_code=200,
            native=_native_message(response),
        )

    def get_context_limit(self) -> int | None:
        if hasattr(self, '_cached_context_limit'):
            return self._cached_context_limit

        import anthropic  # noqa: PLC0415
        try:
            with self._get_client() as client:
                info = client.models.retrieve(self.model)
            window = getattr(info, 'max_input_tokens', None)
            if not isinstance(window, int) or isinstance(window, bool) or window <= 0:
                logger.warning(
                    "[AnthropicClient] Model %s published no usable max_input_tokens "
                    "— sizing at %d",
                    self.model, DEFAULT_WINDOW,
                )
                window = DEFAULT_WINDOW
        except anthropic.APIStatusError as exc:
            logger.warning(
                "[AnthropicClient] Model lookup for %s was refused with HTTP %s (%s) "
                "— the API is up, so sizing it at %d",
                self.model, exc.status_code, exc, DEFAULT_WINDOW,
            )
            window = DEFAULT_WINDOW
        except Exception as exc:
            logger.warning(
                "[AnthropicClient] Model lookup for %s failed: %s "
                "— leaving the window unset to re-probe on the next send",
                self.model, exc,
            )
            window = None

        self._cached_context_limit: int | None = window
        return self._cached_context_limit
