from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.memory_search import MemorySearch
from configs.enums.param_key import Keys
from contracts.params.memory_write_params_bag import (
    MemoryWriteItem,
    MemoryWriteParamsBag,
)
from contracts.params.param_bag import ParamBag
from models.memory import MemoryRow
from services.locale_service import local_now

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class MemoryWrite(Ability[MemoryWriteParamsBag]):
    """Save memories worth recalling later, or rewrite existing ones in place."""

    SYSTEM = True
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "memory_write"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": ("memories",)}
    PARAMS: ClassVar[type[ParamBag] | None] = MemoryWriteParamsBag

    def get_summary(self) -> str:
        return (
            "Save memories worth recalling later, or rewrite existing ones in place.\n"
            "Worth keeping: who the person is and what matters to them, their plans and "
            "commitments, decisions and why, corrections, and findings that took real work.\n"
            "Not worth keeping: small talk, passing moods, what is only true right now, "
            "and what can be looked up again in seconds."
        )

    def get_examples(self) -> list[str]:
        return [
            "memories=[{'line': 'He takes his coffee black, no sugar', "
            "'body': 'Asked twice at the cafe and confirmed it himself', "
            "'keywords': 'coffee, drink, preference'}, "
            "{'line': 'His daughter starts school in September', "
            "'body': 'so mornings are tight and school runs are his', "
            "'keywords': 'daughter, school, family', 'date': '2026-03-02'}]",
            "memories=[{'line': 'Chose SQLite WAL so the worker and the API share one DB', "
            "'body': 'because the scheduler writes while the API reads, we have WAL', "
            "'keywords': 'database, sqlite, wal, decision', 'date': '2026-03-07'}]",
            "memories=[{'line': 'He prefers one memory per fact, never a paragraph', "
            "'body': 'correcting how his memories are written, not a style note', "
            "'keywords': 'memory, correction', 'id': 12}]",
        ]

    def get_search_tooltip(self) -> str:
        return "save or rewrite memories"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            "memories": {
                "type": "array",
                "minItems": 1,
                "maxItems": MemoryWriteParamsBag.MAX_MEMORIES,
                "description": "The memories to save or rewrite in this call, one object each.",
                "items": {
                    "type": "object",
                    "properties": {
                        Keys.line: {
                            "type": "string",
                            "description": (
                                f"One sentence that stands alone, at most "
                                f"{MemoryWriteParamsBag.MAX_LINE_WORDS} words. "
                                "It is what a search shows first."
                            ),
                        },
                        Keys.body: {
                            "type": "string",
                            "description": (
                                f"The detail, terse, {MemoryWriteParamsBag.MIN_BODY_WORDS} "
                                f"to {MemoryWriteParamsBag.MAX_BODY_WORDS} words. "
                                '"Because of X, we have Y" works well.'
                            ),
                        },
                        Keys.keywords: {
                            "type": "string",
                            "description": (
                                f"Comma-separated, 1 to {MemoryWriteParamsBag.MAX_KEYWORDS} "
                                "words or short phrases someone would use to ask about it, "
                                "synonyms included."
                            ),
                        },
                        Keys.date: {
                            "type": "string",
                            "description": "When it happened, YYYY-MM-DD. Defaults to today.",
                        },
                        Keys.id: {
                            "type": "integer",
                            "description": (
                                "An existing memory's id. Rewrites that memory in place "
                                "instead of saving a new one. ONLY supply this if you already "
                                "have the memory you're replacing in context and you're "
                                "confident the new memory supersedes it."
                            ),
                        },
                    },
                    "required": [Keys.line, Keys.body, Keys.keywords],
                },
            },
        },
        "required": ["memories"],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: MemoryWriteParamsBag) -> ToolResult:
        mp = cast("MessageProcessor", self.mp)
        user_id = mp.config.user_id
        saved: list[str] = []
        skipped: list[tuple[int, str, str]] = [
            (rejection.position, rejection.line, rejection.reason)
            for rejection in params.rejections
        ]
        for item in params.items:
            reason = self._refusal(user_id, item)
            if reason is None:
                saved.append(self._save(user_id, item))
            else:
                skipped.append((item.position, item.line, reason))
        if not skipped:
            return ToolResult.ok("\n".join(saved))
        tail = "Not saved:\n" + "\n".join(self._named(entry) for entry in sorted(skipped))
        message = tail if not saved else "\n".join(saved) + "\n\n" + tail
        fix = "fix only the memories listed and send just those again"
        if saved:
            fix += " — the rest are already saved"
        return ToolResult.err(
            message,
            code="invalid-param",
            hint=f"{fix}; a link or 'id' must name a memory {MemorySearch.NAME} returned.",
        )

    @staticmethod
    def _named(entry: tuple[int, str, str]) -> str:
        position, line, reason = entry
        return f"memory {position} ('{line}'): {reason}" if line else f"memory {position}: {reason}"

    @staticmethod
    def _refusal(user_id: int, item: MemoryWriteItem) -> str | None:
        missing = MemoryRow.missing_ids(user_id, item.link_ids)
        if missing:
            named = ", ".join(f"[[{memory_id}]]" for memory_id in missing)
            return f"body links to memories that do not exist: {named}"
        if item.memory_id is not None and MemoryRow.missing_ids(user_id, [item.memory_id]):
            return f"no memory holds id {item.memory_id}"
        return None

    @staticmethod
    def _save(user_id: int, item: MemoryWriteItem) -> str:
        happened_on = item.date
        if happened_on is None and item.memory_id is None:
            happened_on = local_now(user_id).date().isoformat()
        row_id, stored_on = MemoryRow.write(
            user_id,
            line=item.line,
            body=item.body,
            keywords=item.keywords,
            happened_on=happened_on,
            link_ids=item.link_ids,
            memory_id=item.memory_id,
        )
        verb = "Rewrote" if item.memory_id is not None else "Saved"
        return f"{verb} #{row_id} ({stored_on}) {item.line}"
