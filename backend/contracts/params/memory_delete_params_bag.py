from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class MemoryDeleteParamsBag(ParamBag):
    """Typed input of ``memory_delete``: ``memory_id``, the memory to remove, and the
    optional ``replaced_by`` that its links are re-pointed at."""

    memory_id: int
    replaced_by: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        """Invoked by DispatchService._run, through ability.PARAMS."""
        memory_id = cls.require_int(params, "memory_id", lo=1)
        if isinstance(memory_id, ToolResult):
            return memory_id
        replaced_by = cls.opt_int(params, "replaced_by", lo=1)
        if isinstance(replaced_by, ToolResult):
            return replaced_by
        if replaced_by is not None and replaced_by == memory_id:
            return ToolResult.err(
                f"A memory cannot replace itself: 'memory_id' and 'replaced_by' are "
                f"both {memory_id}.",
                code="invalid-param",
                hint="drop 'replaced_by' to delete it outright, or pass the id of the "
                "memory that survives.",
            )
        return cls(memory_id=memory_id, replaced_by=replaced_by)
