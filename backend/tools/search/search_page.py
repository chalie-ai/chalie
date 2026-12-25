from __future__ import annotations

from dataclasses import dataclass

from tools.search.search_result import SearchResult


@dataclass(frozen=True, slots=True)
class SearchPage:
    """One page of a category's merged results, with the engines that failed."""

    results: tuple[SearchResult, ...]
    total: int
    number: int
    failures: tuple[tuple[str, str], ...]
