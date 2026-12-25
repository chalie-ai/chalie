from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class SearchEngineParamsBag(ParamBag):
    """The category to search, the plain keywords and the page wanted."""

    category: str
    query: str
    page: int

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        category = cls.require_str(params, Keys.category)
        if isinstance(category, ToolResult):
            return category
        query = cls.require_str(params, Keys.query)
        if isinstance(query, ToolResult):
            return query
        page = cls.opt_int(params, Keys.page, lo=1)
        if isinstance(page, ToolResult):
            return page
        return cls(category=category.lower(), query=query, page=page or 1)
