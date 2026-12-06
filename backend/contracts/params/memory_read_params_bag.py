from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class MemoryReadParamsBag(ParamBag):
    """Typed input of ``memory_read``: ``memory_id``, the row to read in full.
    Whether that id exists is the ability's question, not the bag's."""

    memory_id: int

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        """Invoked by DispatchService._run, through ability.PARAMS."""
        memory_id = cls.require_int(params, "id", lo=1)
        if isinstance(memory_id, ToolResult):
            return memory_id
        return cls(memory_id=memory_id)
