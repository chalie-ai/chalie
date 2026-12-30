from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.memory_search_params_bag import MemorySearchParamsBag
from contracts.params.param_bag import ParamBag
from models.memory import MemoryHit, MemoryRow

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


def pointer(memory_id: int, happened_on: str, line: str) -> str:
    return f"#{memory_id} ({happened_on}) {line}"


def pointer_line(hit: MemoryHit) -> str:
    return f"{pointer(hit.id, hit.happened_on, hit.line)} — keywords: {', '.join(hit.keywords)}"


class MemorySearch(Ability[MemorySearchParamsBag]):
    """Walk the memories index by keyword, one pointer line per hit."""

    SYSTEM = True
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "memory_search"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.keywords,)}
    PARAMS: ClassVar[type[ParamBag] | None] = MemorySearchParamsBag

    def get_summary(self) -> str:
        from abilities.memory_read import MemoryRead  # noqa: PLC0415

        return (
            "Find memories by keyword. Returns one pointer per memory, "
            f"#id (date) line, with its keywords. Open one with {MemoryRead.NAME}."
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
        mp = cast("MessageProcessor", self.mp)
        hits = MemoryRow.search(mp.config.user_id, params.keywords)
        if not hits:
            return ToolResult.ok(f"No memories match: {', '.join(params.keywords)}.")
        return ToolResult.ok("\n".join(pointer_line(hit) for hit in hits))
