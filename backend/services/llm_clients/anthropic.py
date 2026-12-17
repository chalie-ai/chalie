from __future__ import annotations

import json
import logging
from collections.abc import Sequence
from dataclasses import replace
from typing import TYPE_CHECKING, ClassVar, Optional, cast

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
from services.llm_clients.context_window import DEFAULT_WINDOW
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
from services.llm_transport import PlainTransport, ProviderHttpError, StreamDelta, WireRequest
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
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


def _uses_binding_beta(body: dict[str, object]) -> bool:
    thinking = body.get('thinking')
    return (
        isinstance(thinking, dict)
        and thinking.get('type') == 'adaptive'
        and 'block_binding' in thinking
    )


def _payload_has_thinking(payload: dict[str, object]) -> bool:
    content = payload.get('content')
    if not isinstance(content, list):
        return False
    return any(
        isinstance(block, dict) and block.get('type') == 'thinking'
        for block in content
    )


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

    STREAMS: ClassVar[bool] = True

    RATE_LIMIT_PROVIDER: ClassVar[str] = 'anthropic'

    TRANSPORT: ClassVar[type] = PlainTransport

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        from services.provider_probe import fetch_anthropic_models  # noqa: PLC0415
        return fetch_anthropic_models(api_key)

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model', 'claude-haiku-4-5-20251001'))
        self.socket_abort = SocketAbort()
        self._last_level: ThinkingLevel = ThinkingLevel.NONE

    def abort(self) -> None:
        self.socket_abort.abort()

    def _get_client(self) -> "_anthropic_mod.Anthropic":
        import anthropic
        from services.llm_service import _resolve_api_key, _app_user_agent  # noqa: PLC0415
        host = self._config.get('host')
        return anthropic.Anthropic(
            api_key=_resolve_api_key(self._config),
            base_url=host if isinstance(host, str) and host else None,
            timeout=None,
            max_retries=0,
            http_client=anthropic.DefaultHttpxClient(timeout=None, event_hooks=self.socket_abort.hooks()),
            default_headers={"User-Agent": _app_user_agent()},
        )

    def _thinking_native(self, level: ThinkingLevel, max_tokens: int) -> dict[str, object]:
        shape, none_mode, binding = _thinking_shape(self.model)
        if shape == 'budget':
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
        effort = ANTHROPIC_EFFORTS[level]
        logger.info(
            "[THINKING] native flag passed: provider=anthropic mode=%s model=%s effort=%s",
            level.value, self.model, effort,
        )
        return {
            'thinking': _adaptive_thinking(binding),
            'output_config': {'effort': effort},
        }

    def _api_key(self) -> str:
        from services.llm_service import _resolve_api_key  # noqa: PLC0415
        return _resolve_api_key(self._config)

    def _headers(self) -> dict[str, str]:
        from services.llm_service import _app_user_agent  # noqa: PLC0415
        return {
            'x-api-key': self._api_key(),
            'anthropic-version': '2023-06-01',
            'Content-Type': 'application/json',
            'Accept': 'application/json',
            'User-Agent': _app_user_agent(),
        }

    def _request_url(self, path: str) -> str:
        host = cast(str, self._config.get('host') or '') or self.DEFAULT_BASE_URL or 'https://api.anthropic.com'
        return f"{host.rstrip('/')}{path}"

    def wire(self, dto: ProviderApiRequest) -> WireRequest:
        self._last_level = dto.thinking_mode
        max_out = dto.resolve_max_tokens()

        system = (
            [{"type": "text", "text": dto.system, "cache_control": {"type": "ephemeral"}}]
            if dto.cache_prefix
            else dto.system
        )

        messages = _anthropic_convert_messages(dto.messages, self.PLATFORM)
        body: dict[str, object] = {
            'model': self.model,
            'max_tokens': max_out,
            'system': system,
            'messages': _cache_last_block(messages) if dto.cache_prefix else messages,
            **({'tools': dto.tools} if dto.tools else {}),
            **self._thinking_native(dto.thinking_mode, max_out),
        }

        use_beta = _uses_binding_beta(body)
        headers = self._headers()
        if use_beta:
            headers['anthropic-beta'] = ANTHROPIC_THINKING_BINDING_BETA

        return WireRequest(
            url=self._request_url('/v1/messages?beta=true' if use_beta else '/v1/messages'),
            headers=headers,
            body=body,
        )

    def streamed(self, wire: WireRequest) -> WireRequest:
        return replace(wire, body={**wire.body, 'stream': True})

    @staticmethod
    def _fold_content(acc: dict[str, object]) -> list[dict[str, object]]:
        content = acc.setdefault('content', [])
        if not isinstance(content, list):
            content = []
            acc['content'] = content
        return cast('list[dict[str, object]]', content)

    @staticmethod
    def _fold_block(acc: dict[str, object], index: object) -> Optional[dict[str, object]]:
        if not isinstance(index, int):
            return None
        content = acc.get('content')
        if not isinstance(content, list) or not 0 <= index < len(content):
            return None
        block = content[index]
        return block if isinstance(block, dict) else None

    @staticmethod
    def _fold_block_delta(block: dict[str, object], delta: dict[str, object]) -> StreamDelta:
        kind = delta.get('type')
        if kind == 'text_delta':
            text = delta.get('text')
            if isinstance(text, str) and text:
                block['text'] = str(block.get('text') or '') + text
                return StreamDelta(text=text)
        elif kind == 'thinking_delta':
            part = delta.get('thinking')
            if isinstance(part, str):
                block['thinking'] = str(block.get('thinking') or '') + part
                return StreamDelta(thinking=part)
        elif kind == 'signature_delta':
            signature = delta.get('signature')
            if isinstance(signature, str):
                block['signature'] = signature
        elif kind == 'input_json_delta':
            part = delta.get('partial_json')
            if isinstance(part, str):
                block['_partial_json'] = str(block.get('_partial_json') or '') + part
        return StreamDelta()

    def fold(self, acc: dict[str, object], event: dict[str, object]) -> StreamDelta:
        kind = event.get('type')
        if kind == 'message_start':
            message = event.get('message')
            if isinstance(message, dict):
                acc.clear()
                acc.update(cast('dict[str, object]', message))
        elif kind == 'content_block_start':
            block = event.get('content_block')
            index = event.get('index')
            if isinstance(block, dict) and isinstance(index, int) and index >= 0:
                content = self._fold_content(acc)
                while len(content) <= index:
                    content.append({})
                content[index] = block
        elif kind == 'content_block_delta':
            delta = event.get('delta')
            block = self._fold_block(acc, event.get('index'))
            if isinstance(delta, dict) and block is not None:
                return self._fold_block_delta(block, cast('dict[str, object]', delta))
        elif kind == 'content_block_stop':
            block = self._fold_block(acc, event.get('index'))
            if block is not None and '_partial_json' in block:
                raw = block.pop('_partial_json')
                try:
                    block['input'] = json.loads(raw) if isinstance(raw, str) else {}
                except ValueError:
                    block['input'] = {}
        elif kind == 'message_delta':
            delta = event.get('delta')
            if isinstance(delta, dict):
                acc.update(cast('dict[str, object]', delta))
            usage = event.get('usage')
            base = acc.get('usage')
            if isinstance(usage, dict) and isinstance(base, dict):
                base.update(cast('dict[str, object]', usage))
        return StreamDelta()

    def parse(self, payload: dict[str, object], latency_ms: int) -> ProviderApiResponse:
        from anthropic._models import construct_type  # noqa: PLC0415
        from anthropic.types import Message  # noqa: PLC0415
        from anthropic.types.beta import BetaMessage  # noqa: PLC0415

        response = cast(
            "_anthropic_mod.types.Message",
            construct_type(
                type_=BetaMessage if _payload_has_thinking(payload) else Message,
                value=payload,
            ),
        )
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

    def degrade(self, wire: WireRequest, err: ProviderHttpError) -> WireRequest | None:
        body = wire.body
        if not isinstance(body.get('thinking'), dict):
            return None
        error = str(err).lower()
        if not any(term in error for term in ('thinking', 'effort', 'output_config')):
            return None
        logger.info(
            "[THINKING] native flag rejected by provider=anthropic model=%s — retried without",
            self.model,
        )
        stripped = {k: v for k, v in body.items() if k not in ('thinking', 'output_config')}
        if self._last_level is ThinkingLevel.NONE and _thinking_shape(self.model)[1] == 'adaptive_low':
            stripped['output_config'] = {'effort': ANTHROPIC_EFFORTS[ThinkingLevel.LOW]}
        return replace(wire, body=stripped)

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
