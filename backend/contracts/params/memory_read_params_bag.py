"""MemoryReadParamsBag — the typed input contract of the ``memory_read`` ability
(one memory's ``id``, the entry point of a link walk)."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class MemoryReadParamsBag(ParamBag):
    """``memory_id`` — the ``id`` parameter: the row to read in full, together
    with its keywords and the links that point at it. Strict positive integer,
    so an id sent as text is refused here and never coerced; whether the id
    EXISTS is the ability's question, answered by
    :meth:`~models.memory.MemoryRow.read`."""

    memory_id: int

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        memory_id = cls.require_int(params, "id", lo=1)
        if isinstance(memory_id, ToolResult):
            return memory_id
        return cls(memory_id=memory_id)
