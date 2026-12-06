"""MemoryRead — one memory in full, and the links that walk on from it.

Links render through the same :func:`~abilities.memory_search.pointer` shape the
index shows, so the id the model copies is one it already knows. An unknown id is
refused with ``not-found``: a blank memory reads like a memory that says nothing.
"""

from __future__ import annotations

from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.memory_search import MemorySearch, pointer
from configs.enums.param_key import Keys
from contracts.params.memory_read_params_bag import MemoryReadParamsBag
from contracts.params.param_bag import ParamBag
from models.memory import MemoryPointer, MemoryRow


class MemoryRead(Ability[MemoryReadParamsBag]):
    SYSTEM = True
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "memory_read"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.id,)}
    PARAMS: ClassVar[type[ParamBag] | None] = MemoryReadParamsBag

    def get_summary(self) -> str:
        return (
            "Open a memory by id: its body, the memories it links to, "
            "and the memories that link to it."
        )

    def get_examples(self) -> list[str]:
        return ["id=7", "id=12", "id=1"]

    def get_search_tooltip(self) -> str:
        return "read one memory and its links"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.id: {
                "type": "integer",
                "description": f"The memory's id, as the #id of a {MemorySearch.NAME} pointer.",
            },
        },
        "required": [Keys.id],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: MemoryReadParamsBag) -> ToolResult:
        record = MemoryRow.read(params.memory_id)
        if record is None:
            return ToolResult.err(
                f"No memory with id {params.memory_id}.",
                code="not-found",
                hint=f"read the #id of a {MemorySearch.NAME} pointer, or search for the memory.",
            )
        lines: list[str] = [
            pointer(record.id, record.happened_on, record.line),
            f"keywords: {', '.join(record.keywords)}",
            "",
            record.body,
        ]
        # An empty "links to:" heading teaches the model to distrust the render.
        lines.extend(_section("links to:", record.links_out))
        lines.extend(_section("linked from:", record.linked_from))
        return ToolResult.ok("\n".join(lines))


def _section(heading: str, pointers: "list[MemoryPointer]") -> "list[str]":
    """A heading and one pointer per link, or nothing when the list is empty."""
    if not pointers:
        return []
    return ["", heading] + [pointer(p.id, p.happened_on, p.line) for p in pointers]
