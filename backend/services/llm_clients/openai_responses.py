from __future__ import annotations

import hashlib
import json
import logging
from dataclasses import replace
from typing import TYPE_CHECKING, ClassVar, cast

if TYPE_CHECKING:
    from typing import Protocol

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

from exceptions import ProviderResponseError
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import OPENAI_NONE_FALLBACK_EFFORT
from services.llm_transport import ProviderHttpError, StreamDelta, WireRequest
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    native_message,
    without_native,
)

logger = logging.getLogger(__name__)


def _responses_convert_messages(messages: "list[_Msg]", platform: str) -> "list[_Msg]":
    result: "list[_Msg]" = []
    for msg in messages:
        native = native_message(msg, platform)
        if native is not None:
            result.extend(cast("list[_Msg]", native.get('items') or []))
        elif msg['role'] == 'assistant' and msg.get('tool_calls'):
            if msg.get('content'):
                result.append({"role": "assistant", "content": msg['content']})
            for tc in cast("list[_Msg]", msg['tool_calls']):
                result.append({
                    "type": "function_call",
                    "call_id": cast(str, tc['id']),
                    "name": cast(str, tc['name']),
                    "arguments": json.dumps(tc['input']),
                })
        elif msg['role'] == 'tool':
            result.append({
                "type": "function_call_output",
                "call_id": msg['tool_call_id'],
                "output": str(msg.get('content') or ''),
            })
        else:
            images = cast("list[_Msg]", msg.get('images') or [])
            if images:
                parts: "list[_Msg]" = []
                if msg.get('content'):
                    parts.append({"type": "input_text", "text": msg['content']})
                for img in images:
                    parts.append({
                        "type": "input_image",
                        "image_url": f"data:{img['mime_type']};base64,{img['data']}",
                    })
                result.append({"role": msg['role'], "content": parts})
            else:
                result.append(without_native(msg))
    return result


class OpenAIResponsesClient(OpenAICompatibleClient):
    """OpenAI / xAI Responses-API client; Chat Completions stay on the base client."""

    RATE_LIMIT_PROVIDER: ClassVar[str] = OpenAICompatibleClient.PLATFORM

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

    @staticmethod
    def _without_thinking_body(body: dict[str, object]) -> dict[str, object]:
        return {k: v for k, v in body.items() if k not in ('reasoning', 'include')}

    def degrade(self, wire: WireRequest, err: ProviderHttpError) -> WireRequest | None:
        from services.llm_service import _is_thinking_rejection  # noqa: PLC0415

        body = wire.body
        if not _is_thinking_rejection(err, body):
            return None
        reasoning = body.get('reasoning')
        effort = cast('dict[str, object]', reasoning).get('effort') if isinstance(reasoning, dict) else None
        if effort == 'none':
            logger.info(
                "[THINKING] native flag %r rejected by provider=%s model=%s — retried with minimal",
                effort, self.PLATFORM, self.model,
            )
            return replace(
                wire,
                body={
                    **self._without_thinking_body(body),
                    'reasoning': {'effort': OPENAI_NONE_FALLBACK_EFFORT, 'summary': 'auto'},
                    'include': ['reasoning.encrypted_content'],
                },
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

    def wire(self, dto: ProviderApiRequest) -> WireRequest:
        body: dict[str, object] = {
            'model': self.model,
            'instructions': dto.system,
            'input': _responses_convert_messages(dto.messages, self.PLATFORM),
            'max_output_tokens': dto.resolve_max_tokens(),
            'store': False,
        }
        if dto.tools:
            body['tools'] = self._build_responses_tools(dto.tools)

        effort = self._thinking_native(dto.thinking_mode)
        if effort:
            body['reasoning'] = {'effort': effort, 'summary': 'auto'}
            body['include'] = ['reasoning.encrypted_content']
        if dto.cache_prefix:
            body['prompt_cache_key'] = hashlib.sha256(
                f"{self.model}\n{dto.system}".encode()
            ).hexdigest()[:32]

        return WireRequest(
            url=self._request_url('/responses'),
            headers=self._headers(),
            body=body,
        )

    def streamed(self, wire: WireRequest) -> WireRequest:
        return replace(wire, body={**wire.body, 'stream': True})

    def fold(self, acc: dict[str, object], event: dict[str, object]) -> StreamDelta:
        kind = event.get('type')
        delta = event.get('delta')
        piece = delta if isinstance(delta, str) else ''
        if kind == 'response.output_text.delta':
            return StreamDelta(text=piece)
        if kind in ('response.reasoning_summary_text.delta', 'response.reasoning_text.delta'):
            return StreamDelta(thinking=piece)
        if kind in ('response.completed', 'response.failed', 'response.incomplete'):
            response = event.get('response')
            if isinstance(response, dict):
                acc.clear()
                acc.update(cast('dict[str, object]', response))
        return StreamDelta()

    def parse(self, payload: dict[str, object], latency_ms: int) -> ProviderApiResponse:
        from openai._models import construct_type  # noqa: PLC0415
        from openai.types.responses import Response  # noqa: PLC0415
        from services.llm_service import _strip_think_blocks  # noqa: PLC0415

        response = cast("_Response", construct_type(type_=Response, value=payload))

        if response.status == 'failed':
            _error = response.error
            raise ProviderResponseError(
                (_error.message if _error is not None else None) or 'response failed',
                response_code=0,
                provider=self.PLATFORM,
            )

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