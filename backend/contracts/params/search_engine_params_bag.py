from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class SearchEngineParamsBag(ParamBag):
    """The engine to call and the plain keywords to send it."""

    engine: str
    query: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        engine = cls.require_str(params, Keys.engine)
        if isinstance(engine, ToolResult):
            return engine
        query = cls.require_str(params, Keys.query)
        if isinstance(query, ToolResult):
            return query
        return cls(engine=engine.lower(), query=query)
