# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import copy
from abc import ABC
from collections.abc import Callable
from dataclasses import dataclass
from typing import TYPE_CHECKING, ClassVar

if TYPE_CHECKING:
    from configs.enums.config_type import ConfigTypeEnum
    from configs.enums.policy_channel import PolicyChannel
    from models.tool_call import ToolCall


@dataclass(frozen=True)
class ProcessorConfig(ABC):
    """Everything that varies between channels.  Immutable per-turn."""

    RENDERS_HTML: ClassVar[bool] = False
    RENDERS_CARDS: ClassVar[bool] = False
    BROADCASTS_STATE: ClassVar[bool] = False
    thinking_mode: ClassVar[str | None] = None
    uses_vision_provider: ClassVar[bool] = False
    uses_delegate_provider: ClassVar[bool] = False
    caches_prefix: ClassVar[bool] = True
    spawns_subagents: ClassVar[bool] = False
    re_ask_limit: ClassVar[int] = 0
    prompt_close: ClassVar[str] = ""

    user_id: int
    channel: str
    role: str
    policy_channel: "PolicyChannel"

    always_available: list[str]

    skip_transcript: bool
    skip_input_row: bool
    suppress_history: bool

    memory_seed: bool

    prompt_channel: str | None = None
    external_turn_id: bool = False
    max_steps: int | None = None

    @property
    def system_prompt(self) -> str:
        return ""

    def re_ask(self, text: str) -> str:
        return ""

    def complete_answer(self, text: str, calls: Callable[[], "list[ToolCall]"]) -> str:
        return text

    def type(self) -> "ConfigTypeEnum | None":
        return None

    def type_value(self) -> "str | None":
        config_type = self.type()
        return config_type.value if config_type is not None else None

    def on_channel(self, channel: str) -> "ProcessorConfig":
        clone = copy.copy(self)
        object.__setattr__(clone, "channel", channel)
        return clone
