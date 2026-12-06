"""MemorySearch — walk the memories index by keyword.

One pointer line per memory — ``#id (date) line`` plus the keywords that found
it — ranked by how many of the query's keywords a memory carries. Keywords are
matched exactly as stored, and normalised through the same function the write
side indexed with, so a miss can only ever be vocabulary. The body lives behind
:mod:`abilities.memory_read`.
"""

from __future__ import annotations

from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.memory_search_params_bag import MemorySearchParamsBag
from contracts.params.param_bag import ParamBag
from models.memory import MemoryHit, MemoryRow


def pointer(memory_id: int, happened_on: str, line: str) -> str:
    """One memory as the index shows it: ``#<id> (<date>) <line>``. The single
    renderer, so a pointer looks the same wherever the model meets one."""
    return f"#{memory_id} ({happened_on}) {line}"


def pointer_line(hit: MemoryHit) -> str:
    """A hit's pointer, then the keywords it carries — the terms that aim the
    next query without another search to look them up."""
    return f"{pointer(hit.id, hit.happened_on, hit.line)} — keywords: {', '.join(hit.keywords)}"


class MemorySearch(Ability[MemorySearchParamsBag]):
    SYSTEM = True
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "memory_search"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.keywords,)}
    PARAMS: ClassVar[type[ParamBag] | None] = MemorySearchParamsBag

    def get_summary(self) -> str:
        return (
            "Find memories by keyword. Returns one pointer per memory, "
            "#id (date) line, with its keywords. Open one with memory_read."
        )

    def get_examples(self) -> list[str]:
        return [
            "keywords=['coffee']",
            "keywords=['coffee', 'malta', 'trip']",
            "keywords=['python', 'version']",
        ]

    def get_search_tooltip(self) -> str:
        return "search the memories index by keyword"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.keywords: {
                "type": "array",
                "items": {"type": "string"},
                "maxItems": MemorySearchParamsBag.MAX_KEYWORDS,
                "description": (
                    "Every term to look for, matched exactly. A memory carrying "
                    "more of them ranks higher, so a few good terms beat one long one."
                ),
            },
        },
        "required": [Keys.keywords],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: MemorySearchParamsBag) -> ToolResult:
        hits = MemoryRow.search(params.keywords)
        if not hits:
            # Naming the keywords back is what tells the model to re-ask with
            # different words.
            return ToolResult.ok(f"No memories match: {', '.join(params.keywords)}.")
        return ToolResult.ok("\n".join(pointer_line(hit) for hit in hits))
