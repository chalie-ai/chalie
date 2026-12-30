from __future__ import annotations

import json
import logging
import re
from datetime import datetime
from typing import cast

from services.locale_service import to_local
from services.time_utils import PARSE_SENTINEL, parse_utc

logger = logging.getLogger(__name__)


_TAG_RE = re.compile(
    r"""<span\s+id=['"]([a-z][a-z0-9_]*)_(\d+)['"][^>]*>(.*?)</span>""",
    re.DOTALL | re.IGNORECASE,
)

_SKILL_TAG_RE = re.compile(
    r"\A\[(?P<name>\w+)\([^)\n]*\)\]\n(?P<body>.*)\n\[end:(?P=name)\]\s*\Z",
    re.DOTALL,
)


def tags(content: str) -> list[str]:
    return list(dict.fromkeys(f"{m.group(1)}_{m.group(2)}" for m in _TAG_RE.finditer(content)))


def parse(content: str, calls: dict[str, tuple[int, str]], user_id: int) -> list[dict[str, object]]:
    if not content:
        return []

    segments: list[dict[str, object]] = []
    cursor = 0

    for match in _TAG_RE.finditer(content):
        _append_leading_prose(content, cursor, match.start(), segments)
        _append_tag_segment(match, calls, segments, user_id)
        cursor = match.end()

    tail = content[cursor:].strip()
    if tail:
        segments.append({"type": "text", "content": tail})

    if not segments and content.strip():
        segments.append({"type": "text", "content": content.strip()})

    return segments


def card(tool_name: str, result: str | None, user_id: int) -> object | None:
    if not result or "\n\n" not in result:
        return None
    trailer = result.split("\n\n", 1)[1]
    if f"<span id='{tool_name}_" not in trailer and f'<span id="{tool_name}_' not in trailer:
        return None
    return _enrich_payload(tool_name, _extract_data(_unwrap_skill_tag(result).split("\n\n", 1)[0]), user_id)


def _append_leading_prose(content: str, cursor: int, match_start: int, segments: list[dict[str, object]]) -> None:
    if match_start > cursor:
        head = content[cursor:match_start].strip()
        if head:
            segments.append({"type": "text", "content": head})


def _append_tag_segment(
    match: re.Match[str], calls: dict[str, tuple[int, str]], segments: list[dict[str, object]], user_id: int,
) -> None:
    tag = f"{match.group(1)}_{match.group(2)}"
    synthesis = match.group(3).strip()

    found = calls.get(tag)
    if found is not None:
        call_id, created_at = found
        segments.append({
            "type": "rich",
            "tag": tag,
            "synthesis": synthesis,
            "tool_call_id": call_id,
            "created_at": _segment_anchor(created_at, user_id),
        })
    else:
        logger.warning("rich_media: orphan tag %s — no matching tool_call result found", tag)
        if synthesis:
            segments.append({"type": "text", "content": synthesis})


def _segment_anchor(raw: str | datetime | None, user_id: int) -> str | None:
    if not raw:
        return None
    parsed = parse_utc(raw)
    return None if parsed == PARSE_SENTINEL else to_local(parsed, user_id).isoformat()


def _enrich_payload(tool_name: str, payload: object, user_id: int) -> object:
    if not isinstance(payload, dict):
        return payload
    try:
        from abilities._registry import AbilityRegistry
        ability = AbilityRegistry.get(tool_name)
    except Exception:
        return payload
    if ability is None:
        return payload
    try:
        return ability.enrich_rich_payload(payload, user_id)
    except Exception as exc:
        logger.warning(
            "rich_media: enrich_rich_payload(%s) failed — falling back to raw payload: %s",
            tool_name, exc,
        )
        return payload


def _unwrap_skill_tag(result: str) -> str:
    match = _SKILL_TAG_RE.match(result)
    return match.group("body") if match else result


def _extract_data(head: str) -> object:
    try:
        return cast(object, json.loads(head.strip()))
    except ValueError:
        return head.strip()
