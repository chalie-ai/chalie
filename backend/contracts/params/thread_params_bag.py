"""The typed input contracts of the tools that reach the person's other chat
threads: ``list_threads`` takes nothing, ``message_thread`` takes the thread's
``thread_id`` with the message to send it.

``thread_id`` is the number ``list_threads`` gives — a thread's turn number on
the person's own channel. It must be sent as an integer of at least 1: strict,
as every integer parameter, so digits sent as text are refused here, before
``run()``, never coerced.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class ListThreadsParams(ParamBag):
    """Empty bag — ``list_threads`` accepts no parameters."""

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        return cls()


@dataclass(frozen=True, slots=True)
class MessageThreadParams(ParamBag):
    """``thread_id`` — the thread to message; ``message`` — what to send it."""

    thread_id: int
    message: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(thread_id := cls.require_int(params, Keys.thread_id, lo=1), ToolResult):
            return thread_id
        if isinstance(message := cls.require_str(params, Keys.message), ToolResult):
            return message
        return cls(thread_id=thread_id, message=message)
