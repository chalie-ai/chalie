from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class SearchResult:
    """One hit returned by a search engine."""

    title: str
    url: str
    snippet: str
    date: str
