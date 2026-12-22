from __future__ import annotations

from dataclasses import dataclass, field
from typing import Optional, cast

from configs.enums.provider_type import ProviderType
from configs.enums.thinking_level import ThinkingLevel

DEFAULT_WINDOW_CAP = 256_000

MAX_CONTEXT_WINDOW = 10_000_000

TOKEN_LIMIT_STRINGS = frozenset({
    'token limit',
    'context length',
    'too long',
    'maximum context',
    'input too large',
    'request payload size',
    'exceeds the limit',
    'context window',
    'context size',
    'maximum number of tokens',
    'size limit exceeded by',
    'tokens in the prompt cannot exceed',
})


def is_token_limit_message(text: str | None) -> bool:
    return any(s in (text or '').lower() for s in TOKEN_LIMIT_STRINGS)


def native_message(msg: dict[str, object], provider: str) -> Optional[dict[str, object]]:
    native = msg.get("native")
    if isinstance(native, dict) and native.get("provider") == provider:
        return cast("dict[str, object]", native["message"])
    return None


def without_native(msg: dict[str, object]) -> dict[str, object]:
    if "native" not in msg:
        return msg
    return {key: value for key, value in msg.items() if key != "native"}


@dataclass
class ProviderApiRequest:
    system: str
    messages: list[dict[str, object]]

    type: ProviderType = field(default=ProviderType.CHAT)

    tools: Optional[list[dict[str, object]]] = field(default=None)
    thinking_mode: ThinkingLevel = field(default=ThinkingLevel.MEDIUM)
    format: str = field(default="text")
    cache_prefix: bool = field(default=True)

    max_tokens: Optional[int] = field(default=None)

    context_window: Optional[int] = field(default=None)

    def resolve_max_tokens(self) -> int:
        if self.max_tokens is not None:
            return self.max_tokens
        if self.context_window is None:
            raise ValueError(
                "resolve_max_tokens() needs either an explicit max_tokens or a "
                "context_window stamped by ProviderService.send()"
            )
        return max(int(self.context_window * 0.1), 8000)


@dataclass
class ProviderApiResponse:
    text: str
    model: str
    provider: Optional[str] = None
    tokens_input: Optional[int] = None
    tokens_output: Optional[int] = None
    tokens_thinking: Optional[int] = None
    tokens_cache_read: Optional[int] = None
    tokens_cache_create: Optional[int] = None
    tool_calls: Optional[list[dict[str, object]]] = None
    stop_reason: Optional[str] = None
    latency_ms: Optional[int] = None
    prefill_ms: Optional[float] = None
    decode_ms: Optional[float] = None
    thinking_block: Optional[str] = None
    response_code: Optional[int] = None
    native: Optional[dict[str, object]] = None
