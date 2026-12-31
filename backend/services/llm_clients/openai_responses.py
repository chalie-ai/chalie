from __future__ import annotations

import json
import logging
import time
from typing import TYPE_CHECKING, Callable, cast

if TYPE_CHECKING:
    from typing import Protocol

    import openai as _openai_mod

    _Msg = dict[str, object]

    class _TextPart(Protocol):
        text: "str | None"

    class _Item(Protocol):
        type: str
        content: "list[_TextPart] | None"
        summary: "list[_TextPart] | None"
        call_id: "str | None"
        name: "str | None"
        arguments: "str | None"

        def model_dump(self, exclude_none: bool = False) -> dict[str, object]: ...

    class _ResponseError(Protocol):
        message: "str | None"

    class _Response(Protocol):
        model: str
        status: "str | None"
        error: "_ResponseError | None"
        output: "list[_Item]"

from exceptions import ProviderResponseError, VideoNotAccepted
from services.llm_clients import media
from services.llm_clients.openai_compatible import (
    OpenAICompatibleClient,
    stable_conversation_key,
)
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)


def _entries(value: object) -> "list[_Msg]":
    return cast("list[_Msg]", value)


def _responses_assistant_message(msg: "_Msg") -> "list[_Msg]":
    result: "list[_Msg]" = []
    if msg.get('content'):
        result.append({"role": "assistant", "content": msg['content']})
    for tc in _entries(msg['tool_calls']):
        result.append({
            "type": "function_call",
            "call_id": cast(str, tc['id']),
            "name": cast(str, tc['name']),
            "arguments": json.dumps(tc['input']),
        })
    return result


def _responses_tool_message(msg: "_Msg") -> "_Msg":
    return {
        "type": "function_call_output",
        "call_id": msg['tool_call_id'],
        "output": str(msg.get('content') or ''),
    }


def _responses_image_message(msg: "_Msg", images: "list[_Msg]") -> "_Msg":
    parts: "list[_Msg]" = []
    if msg.get('content'):
        parts.append({"type": "input_text", "text": msg['content']})
    for img in images:
        if media.is_video(img):
            raise VideoNotAccepted()
        parts.append({
            "type": "input_image",
            "image_url": f"data:{img['mime_type']};base64,{img['data']}",
        })
    return {"role": msg['role'], "content": parts}


def _responses_convert_message(msg: "_Msg", platform: str) -> "list[_Msg]":
    native = native_message(msg, platform)
    if native is not None:
        return _entries(native.get('items') or [])
    if msg['role'] == 'assistant' and msg.get('tool_calls'):
        return _responses_assistant_message(msg)
    if msg['role'] == 'tool':
        return [_responses_tool_message(msg)]
    images = _entries(msg.get('images') or [])
    if images:
        return [_responses_image_message(msg, images)]
    return [without_native(msg)]


def _responses_convert_messages(messages: "list[_Msg]", platform: str) -> "list[_Msg]":
    result: "list[_Msg]" = []
    for msg in messages:
        result.extend(_responses_convert_message(msg, platform))
    return result


def _is_reasoning_rejection(exc: BaseException, create_kwargs: dict[str, object]) -> bool:
    if 'reasoning' not in create_kwargs:
        return False
    text = str(exc).lower()
    return 'reasoning' in text or 'effort' in text


class OpenAIResponsesClient(OpenAICompatibleClient):

    def _build_responses_tools(self, tools: "list[_Msg]") -> "list[_Msg]":
        return [
            {
                "type": "function",
                "name": t['name'],
                "description": t.get('description', ''),
                "parameters": t.get('input_schema') or {"type": "object", "properties": {}},
                "strict": False,
            }
            for t in tools
        ]

    def _create_callable(self, client: "_openai_mod.OpenAI") -> "Callable[..., object]":
        return cast("Callable[..., object]", client.responses.create)

    def _rate_limit_provider(self) -> str:
        return self.PLATFORM

    @staticmethod
    def _effort_of(create_kwargs: dict[str, object]) -> object | None:
        reasoning = create_kwargs.get('reasoning')
        if isinstance(reasoning, dict):
            return cast("dict[str, object]", reasoning).get('effort')
        return None

    @staticmethod
    def _with_effort(create_kwargs: dict[str, object], effort: object) -> dict[str, object]:
        create_kwargs['reasoning'] = {'effort': effort, 'summary': 'auto'}
        create_kwargs['include'] = ['reasoning.encrypted_content']
        return create_kwargs

    @staticmethod
    def _thinking_rejected(exc: BaseException, create_kwargs: dict[str, object]) -> bool:
        return _is_reasoning_rejection(exc, create_kwargs)

    @staticmethod
    def _without_thinking_keys(create_kwargs: dict[str, object]) -> dict[str, object]:
        return {k: v for k, v in create_kwargs.items() if k not in ('reasoning', 'include')}

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        from services.llm_service import _strip_think_blocks  # noqa: PLC0415

        start = time.time()

        create_kwargs: dict[str, object] = {
            'model': self.model,
            'instructions': dto.system,
            'input': _responses_convert_messages(dto.messages, self.PLATFORM),
            'max_output_tokens': dto.resolve_max_tokens(),
            'store': False,
        }
        if dto.tools:
            create_kwargs['tools'] = self._build_responses_tools(dto.tools)

        effort = self._thinking_native(dto.thinking_mode)
        if effort:
            create_kwargs['reasoning'] = {'effort': effort, 'summary': 'auto'}
            create_kwargs['include'] = ['reasoning.encrypted_content']
        if dto.cache_prefix:
            create_kwargs['prompt_cache_key'] = stable_conversation_key(self.model, dto.system)

        with self._get_client() as client:
            response = cast("_Response", self._invoke_create(client, create_kwargs))

        if response.status == 'failed':
            _error = response.error
            raise ProviderResponseError(
                (_error.message if _error is not None else None) or 'response failed',
                response_code=0,
                provider=self.PLATFORM,
            )

        latency_ms = int((time.time() - start) * 1000)

        text_parts: "list[str]" = []
        thinking_parts: "list[str]" = []
        tool_calls: "list[_Msg]" = []
        native_items: "list[dict[str, object]]" = []
        for item in response.output:
            dumped = item.model_dump(exclude_none=True)
            if item.type == 'reasoning' and 'encrypted_content' not in dumped:
                continue
            native_items.append(dumped)
            if item.type == 'message':
                for part in item.content or []:
                    if getattr(part, 'type', None) in ('output_text', 'refusal'):
                        text_parts.append(part.text or '')
            elif item.type == 'function_call':
                try:
                    parsed: object = json.loads(item.arguments) if item.arguments else {}
                except json.JSONDecodeError:
                    parsed = {}
                tool_calls.append({
                    'id': item.call_id,
                    'name': item.name,
                    'input': parsed,
                })
            elif item.type == 'reasoning':
                for part in item.summary or []:
                    if part.text:
                        thinking_parts.append(part.text)
        text, think_trace = _strip_think_blocks("".join(text_parts))

        thinking_block: str | None = None
        _summary = "".join(thinking_parts)
        if _summary.strip():
            thinking_block = _summary.strip()
        if thinking_block is None and think_trace:
            thinking_block = think_trace

        stop_reason: str | None = response.status
        if stop_reason == 'incomplete':
            _details = getattr(response, 'incomplete_details', None)
            _reason = getattr(_details, 'reason', None)
            if isinstance(_reason, str):
                stop_reason = _reason

        usage = getattr(response, 'usage', None)
        input_tokens = getattr(usage, 'input_tokens', 0) or 0
        output_tokens = getattr(usage, 'output_tokens', 0) or 0
        _input_details = getattr(usage, 'input_tokens_details', None)
        tokens_cache_read = getattr(_input_details, 'cached_tokens', None) if _input_details else None
        _output_details = getattr(usage, 'output_tokens_details', None)
        _reasoning_tokens = getattr(_output_details, 'reasoning_tokens', None) if _output_details else None
        tokens_input = input_tokens - (tokens_cache_read or 0)

        log_fn = logger.info if (text and text.strip()) or tool_calls else logger.warning
        log_fn(
            "[%s] model=%s tokens=%d+%d latency=%dms finish=%s%s",
            type(self).__name__,
            response.model,
            input_tokens,
            output_tokens,
            latency_ms,
            stop_reason,
            f" tools={len(tool_calls)}" if tool_calls else "",
        )

        return ProviderApiResponse(
            text=text,
            model=response.model,
            provider=self.PLATFORM,
            tokens_input=tokens_input,
            tokens_output=output_tokens,
            tokens_thinking=_reasoning_tokens,
            tokens_cache_read=tokens_cache_read,
            latency_ms=latency_ms,
            prefill_ms=None,
            decode_ms=None,
            tool_calls=tool_calls or None,
            stop_reason=stop_reason,
            thinking_block=thinking_block,
            response_code=200,
            native={
                "role": "assistant",
                "items": native_items,
            },
        )
