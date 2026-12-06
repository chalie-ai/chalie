"""MemorySearchParamsBag — the typed input contract of the ``memory_search``
ability (the keywords to walk the index by).

The keywords are normalised through the SAME function the write side indexes
with (:func:`~contracts.params.memory_write_params_bag.normalise_keyword`), so
a search can only miss on vocabulary, never on case or spacing:
:class:`~models.memory.MemoryRow` matches stored keywords exactly and never
rewrites them, so this is the one place that form can be decided.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import ClassVar, Self

from abilities._result import ToolResult
from contracts.params.memory_write_params_bag import normalise_keyword
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class MemorySearchParamsBag(ParamBag):
    """``keywords`` — every term to look for, normalised and deduplicated in
    order; the store ranks a hit by how many of them it carries, so a wider set
    is a better query than a longer one, up to the cap."""

    #: Bounds the query: how many terms one search may ask with.
    MAX_KEYWORDS: ClassVar[int] = 24

    keywords: tuple[str, ...]

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        keywords = cls.require_str_list(params, "keywords")
        if isinstance(keywords, ToolResult):
            return keywords
        normalised: list[str] = []
        for index, raw_keyword in enumerate(keywords):
            keyword = normalise_keyword(raw_keyword)
            if not keyword:
                return ToolResult.err(
                    f"'keywords' item {index} is empty after normalising.",
                    code="invalid-param",
                    hint="every keyword must be non-blank text.",
                )
            if keyword not in normalised:
                normalised.append(keyword)
        if len(normalised) > cls.MAX_KEYWORDS:
            return ToolResult.err(
                f"'keywords' accepts at most {cls.MAX_KEYWORDS} (received {len(normalised)} distinct).",
                code="invalid-param",
                hint="keep the terms that carry the meaning, drop the rest.",
            )
        return cls(keywords=tuple(normalised))
