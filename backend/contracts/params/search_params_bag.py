from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class SearchParamsBag(ParamBag):
    """The category to search and the plain keywords to send its engines."""

    category: str
    query: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        category = cls.require_str(params, Keys.category)
        if isinstance(category, ToolResult):
            return category
        query = cls.require_str(params, Keys.query)
        if isinstance(query, ToolResult):
            return query
        return cls(category=category.lower(), query=query)
