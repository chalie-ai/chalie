"""MemoryWriteParamsBag — the typed input contract of the ``memory_write``
ability (``line`` + ``body`` + ``keywords``, plus the optional ``date`` it
happened on and the optional ``id`` of the memory being rewritten in place).

Shape only, never truth: the bag normalises and bounds every field and parses
the ``[[id]]`` links out of the body, but it never opens a connection — whether
a link target EXISTS is the ability's question, answered against the store by
:meth:`~models.memory.MemoryRow.missing_ids`.

It also owns keyword normalisation. :class:`~models.memory.MemoryRow` compares
stored keywords exactly as handed over and never rewrites them, so the write
and the search side must agree on one form before either reaches it:
:func:`normalise_keyword` is that form, and the search bag
(:mod:`contracts.params.memory_search_params_bag`) imports it from here.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from datetime import date
from typing import ClassVar, Self

from abilities._result import ToolResult
from contracts.params.param_bag import ParamBag

#: One ``[[...]]`` token as the model wrote it, capturing the inside verbatim so
#: a malformed token can be named back to it. The negated bracket class stops
#: the capture at an inner bracket, so ``[[[7]]]`` still yields ``7``.
_LINK_TOKEN = re.compile(r"\[\[([^\[\]]*)\]\]")

#: A link id is plain ASCII digits. ``[0-9]`` rather than ``\\d`` on purpose:
#: ``\d`` matches full-width and superscript digits, which ``int()`` then
#: refuses — the scan would hand the model an error it cannot see the reason for.
_LINK_ID = re.compile("[0-9]+")

#: The whole wire shape of ``date``; the calendar truth of the value is
#: ``date.fromisoformat``'s job, checked right after.
_DATE_SHAPE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def normalise_keyword(raw: str) -> str:
    """The single keyword form the store indexes and searches: stripped,
    lowercased, runs of internal whitespace collapsed to one space
    (``'"  Memory   V3 "'`` → ``'"memory v3"'``). ``str.split()`` with no
    argument covers spaces, tabs and newlines in one pass, so a keyword the
    model split across lines still matches."""
    return " ".join(raw.split()).lower()


def _opt_date(params: dict[str, object], key: str) -> str | None | ToolResult:
    """Optional ``YYYY-MM-DD`` date → the stripped text, ``None`` when absent.
    Shape first (four digits, dash, two, dash, two), then calendar truth:
    ``2026-06-31`` has the right shape but is no such day."""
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
    """The ``[[id]]`` links in ``body``, deduplicated in order of appearance.
    One pass collects both sides: every token whose inside is not digits goes to
    ONE error naming all of them, so the model fixes them in one retry instead
    of one per round."""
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
class MemoryWriteParamsBag(ParamBag):
    """``line`` — the one-line summary, single-line; ``body`` — the terse detail,
    whose ``[[id]]`` tokens are the memory's links; ``keywords`` — the ONLY
    indexed field; ``link_ids`` — those links parsed to ids; ``date`` — the day
    it happened on, ``None`` when the model left it out; ``memory_id`` — the
    ``id`` parameter, the existing memory to rewrite in place (``None`` = new)."""

    #: A memory is read back by its ``line`` alone; ~90 characters is the useful
    #: size and 120 the hard cap. Overflow is rejected, never trimmed — a
    #: silently cut summary is a memory whose point is gone.
    MAX_LINE_CHARS: ClassVar[int] = 120
    #: The body stays terse on purpose: it is re-read whole every time a walker
    #: follows a link.
    MAX_BODY_CHARS: ClassVar[int] = 1500
    #: Same reasoning as ``save_map``'s cues: an unbounded keyword list becomes a
    #: paragraph, and a keyword dropped silently is a memory that never surfaces.
    MAX_KEYWORDS: ClassVar[int] = 8
    #: A keyword is a lookup term, not a phrase — past this it stopped being one.
    MAX_KEYWORD_CHARS: ClassVar[int] = 40

    line: str
    body: str
    keywords: tuple[str, ...]
    link_ids: tuple[int, ...]
    date: str | None
    memory_id: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        line = cls.require_str(params, "line")
        if isinstance(line, ToolResult):
            return line
        if len(line.splitlines()) > 1:
            return ToolResult.err(
                "'line' must be one single line.",
                code="invalid-param",
                hint="no line breaks in 'line' — put the detail in 'body'.",
            )
        if len(line) > cls.MAX_LINE_CHARS:
            return ToolResult.err(
                f"'line' exceeds {cls.MAX_LINE_CHARS} characters (received {len(line)}).",
                code="invalid-param",
                hint=f"one short sentence — about 90 characters, at most {cls.MAX_LINE_CHARS}.",
            )
        body = cls.require_str(params, "body")
        if isinstance(body, ToolResult):
            return body
        if len(body) > cls.MAX_BODY_CHARS:
            return ToolResult.err(
                f"'body' exceeds {cls.MAX_BODY_CHARS} characters (received {len(body)}).",
                code="invalid-param",
                hint=f"keep 'body' terse — {cls.MAX_BODY_CHARS} characters at most.",
            )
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
            if len(keyword) > cls.MAX_KEYWORD_CHARS:
                return ToolResult.err(
                    f"'keywords' item {index} exceeds {cls.MAX_KEYWORD_CHARS} characters.",
                    code="invalid-param",
                    hint=f"use one or two words — {cls.MAX_KEYWORD_CHARS} characters at most.",
                )
            if keyword not in normalised:
                normalised.append(keyword)
        if len(normalised) > cls.MAX_KEYWORDS:
            return ToolResult.err(
                f"'keywords' accepts at most {cls.MAX_KEYWORDS} (received {len(normalised)} distinct).",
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
        return cls(
            line=line,
            body=body,
            keywords=tuple(normalised),
            link_ids=link_ids,
            date=date_value,
            memory_id=memory_id,
        )
