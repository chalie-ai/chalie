from __future__ import annotations

import re
from dataclasses import dataclass
from datetime import date
from typing import ClassVar, Self

from abilities._result import ToolResult
from contracts.params.param_bag import ParamBag
from services.markup import extract_plaintext, markdown_to_html

_LINK_TOKEN = re.compile(r"\[\[([^\[\]]*)\]\]")

_LINK_ID = re.compile("[0-9]+")

_DATE_SHAPE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")

_LEADING_MARKER = re.compile(r"^[ \t]*(?:#{1,6}|[-*+])[ \t]+", re.MULTILINE)

_DOUBLE_UNDERSCORE = re.compile(r"(?<!\w)__(?=\S)(.+?)(?<=\S)__(?!\w)", re.DOTALL)


def normalise_keyword(raw: str) -> str:
    return " ".join(raw.split()).lower()


_SHOWN_LINE_CHARS = 80


def _shown_line(entry: object) -> str:
    value = entry.get("line") if isinstance(entry, dict) else None
    if not isinstance(value, str):
        return ""
    shown = " ".join(value.split())
    return shown if len(shown) <= _SHOWN_LINE_CHARS else shown[: _SHOWN_LINE_CHARS - 1] + "…"


def _plain(text: str) -> str:
    unmarked = _DOUBLE_UNDERSCORE.sub(r"\1", _LEADING_MARKER.sub("", text))
    return extract_plaintext(markdown_to_html(unmarked))


def _text(params: dict[str, object], key: str, shape: str, *, one_line: bool = False) -> str | ToolResult:
    value = params.get(key)
    if value is not None and not isinstance(value, str):
        return ToolResult.err(f"'{key}' must be {shape}.", code="invalid-param")
    raw = ParamBag.require_str(params, key)
    if isinstance(raw, ToolResult):
        return raw
    if one_line and len(raw.splitlines()) > 1:
        return ToolResult.err(
            f"'{key}' must be one single line.",
            code="invalid-param",
            hint=f"no line breaks in '{key}' — put the detail in 'body'.",
        )
    plain = _plain(raw)
    if not plain:
        return ToolResult.err(
            f"'{key}' holds only formatting, no text.",
            code="invalid-param",
            hint=f"write '{key}' as plain text; HTML and markdown are removed.",
        )
    return plain


def _opt_date(params: dict[str, object], key: str) -> str | None | ToolResult:
    raw = ParamBag.opt_str(params, key)
    if isinstance(raw, ToolResult):
        return raw
    if raw is None:
        return None
    text = raw.strip()
    if _DATE_SHAPE.fullmatch(text) is None:
        return ToolResult.err(
            f"'{key}' must be a date in 'YYYY-MM-DD' form (got {text!r}).",
            code="invalid-param",
            hint=f"pass '{key}' like '2026-03-07', or omit it.",
        )
    try:
        date.fromisoformat(text)
    except ValueError:
        return ToolResult.err(
            f"'{key}' is not a real calendar date: {text!r}.",
            code="invalid-param",
            hint="'2026-03-07' is real, '2026-06-31' is not — check the month.",
        )
    return text


def _link_ids(body: str) -> tuple[int, ...] | ToolResult:
    ids: list[int] = []
    bad: list[str] = []
    for token in _LINK_TOKEN.findall(body):
        if _LINK_ID.fullmatch(token) is None:
            bad.append(f"[[{token}]]")
        else:
            ids.append(int(token))
    if bad:
        named = ", ".join(dict.fromkeys(bad))
        return ToolResult.err(
            f"Body links must be '[[id]]' with digits only: {named}.",
            code="invalid-param",
            hint="link a memory as '[[7]]' (its id), or drop the brackets.",
        )
    return tuple(dict.fromkeys(ids))


@dataclass(frozen=True, slots=True)
class MemoryWriteItem:

    position: int
    line: str
    body: str
    keywords: tuple[str, ...]
    link_ids: tuple[int, ...]
    date: str | None
    memory_id: int | None


@dataclass(frozen=True, slots=True)
class MemoryWriteRejection:

    position: int
    line: str
    reason: str


@dataclass(frozen=True, slots=True)
class MemoryWriteParamsBag(ParamBag):
    """Typed input of ``memory_write``: the valid ``items`` parsed from the
    ``memories`` list and the ``rejections`` of the ones skipped while parsing."""

    MAX_LINE_WORDS: ClassVar[int] = 20
    MIN_BODY_WORDS: ClassVar[int] = 5
    MAX_BODY_WORDS: ClassVar[int] = 100
    MAX_KEYWORDS: ClassVar[int] = 8
    MAX_KEYWORD_CHARS: ClassVar[int] = 40
    MAX_MEMORIES: ClassVar[int] = 20

    items: tuple[MemoryWriteItem, ...]
    rejections: tuple[MemoryWriteRejection, ...]

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        """Invoked by DispatchService._run, through ability.PARAMS."""
        memories = params.get("memories")
        if not isinstance(memories, list) or not memories:
            return ToolResult.err(
                "Required parameter 'memories' must be a non-empty list.",
                code="missing-params",
                hint="pass 'memories' as a list of objects, each with 'line', 'body' and 'keywords'.",
                valid=("memories",),
            )
        if len(memories) > cls.MAX_MEMORIES:
            return ToolResult.err(
                f"'memories' accepts at most {cls.MAX_MEMORIES} (received {len(memories)}).",
                code="invalid-param",
                hint=f"send at most {cls.MAX_MEMORIES} memories per call.",
            )
        items: list[MemoryWriteItem] = []
        rejections: list[MemoryWriteRejection] = []
        for position, entry in enumerate(memories, start=1):
            parsed = cls._item(position, entry)
            if isinstance(parsed, ToolResult):
                rejections.append(
                    MemoryWriteRejection(
                        position=position,
                        line=_shown_line(entry),
                        reason=f"{parsed.body} ({parsed.hint})" if parsed.hint else str(parsed.body),
                    )
                )
            else:
                items.append(parsed)
        return cls(items=tuple(items), rejections=tuple(rejections))

    @classmethod
    def _item(cls, position: int, entry: object) -> MemoryWriteItem | ToolResult:
        if not isinstance(entry, dict):
            return ToolResult.err(
                "each memory must be an object with 'line', 'body' and 'keywords'.",
                code="invalid-param",
            )
        params: dict[str, object] = entry
        line = _text(params, "line", "one sentence of text", one_line=True)
        if isinstance(line, ToolResult):
            return line
        if len(line.split()) > cls.MAX_LINE_WORDS:
            return ToolResult.err(
                f"'line' exceeds {cls.MAX_LINE_WORDS} words (received {len(line.split())}).",
                code="invalid-param",
                hint=f"one short sentence — {cls.MAX_LINE_WORDS} words at most.",
            )
        body = _text(params, "body", "text")
        if isinstance(body, ToolResult):
            return body
        words = len(body.split())
        if not cls.MIN_BODY_WORDS <= words <= cls.MAX_BODY_WORDS:
            return ToolResult.err(
                f"'body' must be {cls.MIN_BODY_WORDS} to {cls.MAX_BODY_WORDS} words (received {words}).",
                code="invalid-param",
                hint=f"terse detail — {cls.MIN_BODY_WORDS} to {cls.MAX_BODY_WORDS} words.",
            )
        raw_keywords = _text(params, "keywords", "a comma-separated string")
        if isinstance(raw_keywords, ToolResult):
            return raw_keywords
        keywords: list[str] = []
        for part in raw_keywords.split(","):
            keyword = normalise_keyword(part)
            if keyword and keyword not in keywords:
                keywords.append(keyword)
        for keyword in keywords:
            if len(keyword) > cls.MAX_KEYWORD_CHARS:
                return ToolResult.err(
                    f"'keywords' entry {keyword!r} exceeds {cls.MAX_KEYWORD_CHARS} characters.",
                    code="invalid-param",
                    hint=f"use one or two words — {cls.MAX_KEYWORD_CHARS} characters at most.",
                )
        if not 1 <= len(keywords) <= cls.MAX_KEYWORDS:
            return ToolResult.err(
                f"'keywords' must carry 1 to {cls.MAX_KEYWORDS} (received {len(keywords)} distinct).",
                code="invalid-param",
                hint=f"keep the {cls.MAX_KEYWORDS} terms a search would most likely use.",
            )
        date_value = _opt_date(params, "date")
        if isinstance(date_value, ToolResult):
            return date_value
        memory_id = cls.opt_int(params, "id", lo=1)
        if isinstance(memory_id, ToolResult):
            return memory_id
        link_ids = _link_ids(body)
        if isinstance(link_ids, ToolResult):
            return link_ids
        if memory_id is not None and memory_id in link_ids:
            return ToolResult.err(
                f"A memory cannot link to itself: body links to '[[{memory_id}]]' while 'id' is {memory_id}.",
                code="invalid-param",
                hint="remove that link, or pass the other memory's id in 'id'.",
            )
        return MemoryWriteItem(
            position=position,
            line=line,
            body=body,
            keywords=tuple(keywords),
            link_ids=link_ids,
            date=date_value,
            memory_id=memory_id,
        )
