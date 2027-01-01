from __future__ import annotations

from dataclasses import dataclass, field
from typing import Optional

from configs.enums.provider_type import ProviderType
from configs.enums.thinking_level import ThinkingLevel
from models.serializable import Serializable


@dataclass
class ProviderRequest(Serializable):
    """Caller-built, provider-neutral send request."""

    system: str
    messages: list[dict[str, object]]

    type: ProviderType = field(default=ProviderType.CHAT)

    tools: Optional[list[dict[str, object]]] = field(default=None)
    thinking_mode: ThinkingLevel = field(default=ThinkingLevel.MEDIUM)
    format: str = field(default="text")
    cache_prefix: bool = field(default=True)

    max_tokens: Optional[int] = field(default=None)

    def to_dict(self) -> dict[str, object]:
        return {
            "system": self.system,
            "messages": self.messages,
            "type": self.type.value,
            "tools": self.tools,
            "thinking_mode": self.thinking_mode.value,
            "format": self.format,
            "cache_prefix": self.cache_prefix,
            "max_tokens": self.max_tokens,
        }
