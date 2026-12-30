from __future__ import annotations

import json
import logging
import re
from datetime import datetime
from typing import TYPE_CHECKING, cast

from services.locale_service import to_local
from services.time_utils import PARSE_SENTINEL, parse_utc

if TYPE_CHECKING:
    from abilities._ability import Ability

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
    return enrich_payload(tool_name, _extract_data(_unwrap_skill_tag(result).split("\n\n", 1)[0]), user_id)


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
        takes_text = _takes_synthesis(match.group(1))
        segments.append(rich_segment(tag, call_id, created_at, synthesis if takes_text else None, user_id))
        if not takes_text and synthesis:
            segments.append({"type": "text", "content": synthesis})
    else:
        logger.warning("rich_media: orphan tag %s — no matching tool_call result found", tag)
        if synthesis:
            segments.append({"type": "text", "content": synthesis})


def rich_segment(
    tag: str, call_id: int, created_at: str, synthesis: str | None, user_id: int,
) -> dict[str, object]:
    return {
        "type": "rich",
        "tag": tag,
        "synthesis": synthesis,
        "tool_call_id": call_id,
        "created_at": _segment_anchor(created_at, user_id),
    }


def latest_per_object(calls: list[dict[str, object]], placed: set[int]) -> list[dict[str, object]]:
    latest: dict[tuple[str, object], dict[str, object]] = {}
    for call in calls:
        latest[_object_key(call)] = call
    placed_keys = {_object_key(call) for call in calls if cast("int", call["id"]) in placed}
    return [call for call in latest.values() if _object_key(call) not in placed_keys]


def _object_key(call: dict[str, object]) -> tuple[str, object]:
    tool_name = cast("str", call["tool_name"])
    card = call["card"]
    object_id = _card_object_id(tool_name, card)
    return (tool_name, card if object_id is None else object_id)


def _card_object_id(tool_name: str, card: object) -> str | int | None:
    ability = _lookup_ability(tool_name)
    if ability is None or not ability.CARD_OBJECT or not isinstance(card, str):
        return None
    try:
        value: object = json.loads(card)
    except ValueError:
        return None
    for part in ability.CARD_OBJECT:
        if not isinstance(value, dict) or part not in value:
            return None
        value = value[part]
    return value if isinstance(value, (str, int)) else None


def _segment_anchor(raw: str | datetime | None, user_id: int) -> str | None:
    if not raw:
        return None
    parsed = parse_utc(raw)
    return None if parsed == PARSE_SENTINEL else to_local(parsed, user_id).isoformat()


def _lookup_ability(tool_name: str) -> "Ability | None":
    try:
        from abilities._registry import AbilityRegistry
        return AbilityRegistry.get(tool_name)
    except Exception:
        return None


def _takes_synthesis(tool_name: str) -> bool:
    from abilities.image_preview import ImagePreviewAbility

    ability = _lookup_ability(tool_name)
    return tool_name == ImagePreviewAbility.NAME or (
        ability is not None and bool(ability.CARD_INSTRUCTION)
    )


def enrich_payload(tool_name: str, payload: object, user_id: int) -> object:
    if not isinstance(payload, dict):
        return payload
    ability = _lookup_ability(tool_name)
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
