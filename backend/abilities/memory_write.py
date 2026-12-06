"""MemoryWrite — save one memory, or rewrite one in place.

The bag owns the shape; only the store answers whether the linked ids and the
``id`` being rewritten exist, so both are pre-checked and refused by name. An
``id`` replaces keywords and links wholesale — the whole memory again, not a
patch — and a rewrite with no ``date`` keeps the date it already had.

``local_now`` is the one clock allowed to answer "today" for a new memory:
``datetime.now()`` answers in the server's timezone and silently moves a memory
written near midnight.
"""

from __future__ import annotations

from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.memory_search import MemorySearch
from configs.enums.param_key import Keys
from contracts.params.memory_write_params_bag import MemoryWriteParamsBag
from contracts.params.param_bag import ParamBag
from models.memory import MemoryRow
from services.locale_service import local_now


class MemoryWrite(Ability[MemoryWriteParamsBag]):
    SYSTEM = True
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "memory_write"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "": (Keys.line, Keys.body, Keys.keywords)
    }
    PARAMS: ClassVar[type[ParamBag] | None] = MemoryWriteParamsBag

    def get_summary(self) -> str:
        return (
            "Save one memory: a decision, preference, event, fact or correction "
            "worth recalling later. line: one sentence that stands alone, about "
            "90 characters; it is what others see first. body: the detail, terse; "
            '"because of X, we have Y" works well. keywords: up to 8 words or '
            "short phrases someone would use to ask about it, synonyms included. "
            "Link related memories as [[id]]. date: when it happened "
            "(YYYY-MM-DD), default today. id: rewrite that memory in place."
        )

    def get_examples(self) -> list[str]:
        return [
            "line='He takes his coffee black, no sugar' "
            "body='Asked twice at the cafe and confirmed it himself' "
            "keywords=['coffee', 'drink', 'preference']",
            "line='Chose SQLite WAL so the worker and the API share one DB' "
            "body='because the scheduler writes while the API reads, we have WAL' "
            "keywords=['database', 'sqlite', 'wal', 'decision'] date='2026-03-07'",
            "line='He prefers one memory per fact, never a paragraph' "
            "body='correcting how his memories are written' "
            "keywords=['memory', 'correction'] id=12",
        ]

    def get_search_tooltip(self) -> str:
        return "save or rewrite one memory"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.line: {
                "type": "string",
                "description": (
                    f"One sentence that stands alone, at most "
                    f"{MemoryWriteParamsBag.MAX_LINE_CHARS} characters."
                ),
            },
            Keys.body: {
                "type": "string",
                "description": (
                    f"The terse detail, at most {MemoryWriteParamsBag.MAX_BODY_CHARS} "
                    "characters; '[[id]]' tokens in it link other memories."
                ),
            },
            Keys.keywords: {
                "type": "array",
                "items": {"type": "string"},
                "maxItems": MemoryWriteParamsBag.MAX_KEYWORDS,
                "description": "The only searchable field: the terms a search would use.",
            },
            Keys.date: {
                "type": "string",
                "description": "When it happened, 'YYYY-MM-DD'. Defaults to today.",
            },
            Keys.id: {
                "type": "integer",
                "description": "The id of the memory to rewrite in place.",
            },
        },
        "required": [Keys.line, Keys.body, Keys.keywords],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: MemoryWriteParamsBag) -> ToolResult:
        # Every dead link named in one pass, so a bad body is fixed in one retry.
        missing = MemoryRow.missing_ids(params.link_ids)
        if missing:
            named = ", ".join(f"[[{memory_id}]]" for memory_id in missing)
            return ToolResult.err(
                f"Body links to memories that do not exist: {named}.",
                code="invalid-param",
                hint=f"drop the link, or save that memory first — {MemorySearch.NAME} gives its id.",
            )
        # Pre-checked so the model gets `not-found` naming the id instead of the
        # ValueError MemoryRow.write raises to keep its children clean.
        if params.memory_id is not None and MemoryRow.missing_ids([params.memory_id]):
            return ToolResult.err(
                f"No memory with id {params.memory_id} to rewrite.",
                code="not-found",
                hint=f"drop 'id' to save a new memory, or pass the id {MemorySearch.NAME} returned.",
            )
        happened_on = params.date
        if happened_on is None and params.memory_id is None:
            happened_on = local_now().date().isoformat()
        row_id, stored_on = MemoryRow.write(
            line=params.line,
            body=params.body,
            keywords=params.keywords,
            happened_on=happened_on,
            link_ids=params.link_ids,
            memory_id=params.memory_id,
        )
        # The pointer shape back, so the next call's [[id]] and 'id' are at hand.
        verb = "Rewrote" if params.memory_id is not None else "Saved"
        return ToolResult.ok(f"{verb} #{row_id} ({stored_on}) {params.line}")
