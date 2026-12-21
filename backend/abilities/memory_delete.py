from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from configs.enums.channels import Channel
from contracts.params.memory_delete_params_bag import MemoryDeleteParamsBag
from contracts.params.param_bag import ParamBag
from models.memory import MemoryRow

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class MemoryDelete(Ability[MemoryDeleteParamsBag]):
    """Delete one memory and re-point every link to it at the memory that replaces it."""

    SYSTEM = True
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "memory_delete"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": ("memory_id",)}
    PARAMS: ClassVar[type[ParamBag] | None] = MemoryDeleteParamsBag

    def get_summary(self) -> str:
        return (
            "Delete one memory from the keyword index for good. memory_id: the "
            "memory to remove. replaced_by: the id of the memory that supersedes "
            "it, required while other memories still link to it as "
            "'[[memory_id]]' — each of those links, and the token in that body, "
            "then points at replaced_by instead. Use it after merging or rewriting "
            "memories, never to hide something worth keeping. Nothing is recoverable."
        )

    def get_examples(self) -> list[str]:
        return [
            "memory_id=12 replaced_by=7",
            "memory_id=31",
        ]

    def get_search_tooltip(self) -> str:
        return "delete one memory, re-pointing its links at a replacement"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            "memory_id": {
                "type": "integer",
                "description": "The id of the memory to delete.",
            },
            "replaced_by": {
                "type": "integer",
                "description": (
                    "The id of the memory that supersedes it. Required when other "
                    "memories link to 'memory_id'; their links and '[[memory_id]]' "
                    "tokens are rewritten to point here."
                ),
            },
        },
        "required": ["memory_id"],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: MemoryDeleteParamsBag) -> ToolResult:
        channel = self.mp.config.channel if self.mp is not None else None
        if channel != Channel.MEMORY_HYGIENE.value:
            return ToolResult.err(
                f"{self.NAME} runs only on the {Channel.MEMORY_HYGIENE.value} channel.",
                code="channel-restricted",
                hint=f"rewrite the memory in place with {MemoryWrite.NAME} instead; "
                "nothing was deleted.",
            )
        mp = cast("MessageProcessor", self.mp)
        user_id = mp.config.user_id
        replaced_by = params.replaced_by
        if MemoryRow.missing_ids(user_id, [params.memory_id]):
            return ToolResult.err(
                f"No memory with id {params.memory_id} to delete.",
                code="not-found",
                hint=f"pass the id {MemorySearch.NAME} returned — nothing was deleted.",
            )
        if replaced_by is not None and MemoryRow.missing_ids(user_id, [replaced_by]):
            return ToolResult.err(
                f"No memory with id {replaced_by} to re-point the links at.",
                code="not-found",
                hint=f"save the surviving memory first with {MemoryWrite.NAME}, or pass "
                f"an id {MemorySearch.NAME} returned.",
            )
        try:
            rewritten = MemoryRow.delete_with_replacement(
                user_id, params.memory_id, replaced_by,
            )
        except ValueError as exc:
            return ToolResult.err(
                str(exc),
                code="invalid-param",
                hint=f"pass 'replaced_by' as the id of the memory superseding "
                f"#{params.memory_id}, or leave the memory in place.",
            )
        if replaced_by is None:
            return ToolResult.ok(f"Deleted #{params.memory_id}; nothing linked to it.")
        pointing = [memory_id for memory_id in rewritten if memory_id != replaced_by]
        if not pointing:
            return ToolResult.ok(
                f"Deleted #{params.memory_id}; #{replaced_by} supersedes it."
            )
        named = ", ".join(f"#{memory_id}" for memory_id in pointing)
        return ToolResult.ok(
            f"Deleted #{params.memory_id}; {named} now link to #{replaced_by}."
        )
