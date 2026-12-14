from __future__ import annotations

import logging
import time
from collections.abc import Sequence
from typing import TYPE_CHECKING, Callable, ClassVar, Optional, cast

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
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import ANTHROPIC_NONE_THINKING, ANTHROPIC_THINKING_BUDGETS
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


def _anthropic_convert_messages(messages: "list[_Msg]") -> "list[_Msg]":
    result: "list[_Msg]" = []
    i = 0
    while i < len(messages):
        msg = messages[i]
        native = native_message(msg, 'anthropic')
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
    LABEL: ClassVar[str] = 'Anthropic'
    DEFAULT_BASE_URL: ClassVar[str] = ''
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = False

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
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
        return anthropic.Anthropic(
            api_key=_resolve_api_key(self._config),
            timeout=None,
            max_retries=0,
            http_client=anthropic.DefaultHttpxClient(timeout=None, event_hooks=self._abort.hooks()),
            default_headers={"User-Agent": _app_user_agent()},
        )

    def _thinking_native(self, level: ThinkingLevel, max_tokens: int) -> dict[str, object]:
        if level == ThinkingLevel.NONE:
            logger.info(
                "[THINKING] native flag passed: provider=anthropic mode=none model=%s",
                self.model,
            )
            return {'thinking': ANTHROPIC_NONE_THINKING}
        if level == ThinkingLevel.MAX:
            budget = max_tokens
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

    def _invoke_create(self, client: "_anthropic_mod.Anthropic", create_kwargs: dict[str, object]) -> "_anthropic_mod.types.Message":
        import anthropic  # noqa: PLC0415
        try:
            return cast("Callable[..., _anthropic_mod.types.Message]", client.messages.create)(**create_kwargs)
        except anthropic.RateLimitError as exc:
            raise RateLimitError(str(exc), provider='anthropic') from exc
        except (anthropic.BadRequestError, anthropic.APIError) as exc:
            status = getattr(exc, 'status_code', None)
            if status == 413:
                raise ContextLimit(
                    f"Anthropic rejected payload (HTTP 413): {exc}",
                    provider='anthropic',
                ) from exc
            if status == 400 and is_token_limit_message(str(exc)):
                raise ContextLimit(
                    f"Anthropic rejected prompt size (HTTP 400): {exc}",
                    provider='anthropic',
                ) from exc
            if 'thinking' in str(exc).lower() and 'thinking' in create_kwargs:
                logger.info(
                    "[THINKING] native flag rejected by provider=anthropic model=%s — retried without",
                    self.model,
                )
                return cast("Callable[..., _anthropic_mod.types.Message]", client.messages.create)(
                    **{k: v for k, v in create_kwargs.items() if k != 'thinking'}
                )
            raise ProviderResponseError(str(exc), response_code=status or 0, provider='anthropic') from exc

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        max_out = dto.resolve_max_tokens()

        start = time.time()

        system = (
            [{"type": "text", "text": dto.system, "cache_control": {"type": "ephemeral"}}]
            if dto.cache_prefix
            else dto.system
        )

        messages = _anthropic_convert_messages(dto.messages)
        create_kwargs: dict[str, object] = {
            'model': self.model,
            'max_tokens': max_out,
            'system': system,
            'messages': _cache_last_block(messages) if dto.cache_prefix else messages,
            **({'tools': dto.tools} if dto.tools else {}),
            **self._thinking_native(dto.thinking_mode, max_out),
        }

        with self._get_client() as client:
            response = self._invoke_create(client, create_kwargs)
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
            provider='anthropic',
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
