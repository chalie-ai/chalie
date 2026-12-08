from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import READ_CAP_CHARS, ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class ReadParamsBag(ParamBag):
    """Typed input of the read tool: a file path plus an optional character window (offset, length)."""

    source: str
    offset: int
    length: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        source = cls.require_str(params, Keys.source)
        if isinstance(source, ToolResult):
            return source
        offset = cls.opt_int(params, Keys.offset, lo=0)
        if isinstance(offset, ToolResult):
            return offset
        length = cls.opt_int(params, Keys.length, lo=1)
        if isinstance(length, ToolResult):
            return length
        if length is not None and length > READ_CAP_CHARS:
            return ToolResult.err(
                f"'{Keys.length}' must be an integer ≤ {READ_CAP_CHARS}.",
                code="invalid-param",
                hint=f"got {length}; pass at most {READ_CAP_CHARS} characters per call.",
            )
        return cls(
            source=source,
            offset=offset if offset is not None else 0,
            length=length,
        )
