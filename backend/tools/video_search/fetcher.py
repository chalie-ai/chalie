from __future__ import annotations

import logging

from ddgs.exceptions import RatelimitException as DDGRatelimitException

from exceptions import RateLimitException

logger = logging.getLogger(__name__)


def fetch(query: str, limit: int = 5) -> list[dict[str, str]]:
    if not query or not query.strip():
        return []

    limit = max(1, min(5, limit))

    seen: set[str] = set()
    results: list[dict[str, str]] = []

    try:
        from ddgs import DDGS

        raw = list(DDGS().videos(query, max_results=limit))

        for item in raw:
            url = item.get("content") or ""
            if not url or url in seen:
                continue
            seen.add(url)
            results.append(
                {
                    "url": url,
                    "title": item.get("title") or "",
                    "publisher": item.get("publisher") or "",
                    "duration": item.get("duration") or "",
                    "thumbnail": _thumbnail_of(item.get("images")),
                }
            )
    except DDGRatelimitException:
        raise RateLimitException("DDG video search rate-limited")
    except Exception as e:
        logger.warning("[VIDEO_SEARCH] DDG engine error for %r: %s", query, e)
        raise RuntimeError(f"video search engine failed: {e}") from e

    return results[:limit]


def _thumbnail_of(images: object) -> str:
    if not isinstance(images, dict):
        return ""
    for size in ("large", "medium"):
        entry = images.get(size)
        if isinstance(entry, dict):
            candidate = entry.get("url") or ""
        else:
            candidate = entry or ""
        if candidate:
            return str(candidate)
    return ""