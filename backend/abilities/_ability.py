from __future__ import annotations

import copy
import typing
from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, Any, ClassVar, Generic, cast

from typing_extensions import TypeVar

from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from contracts.params.param_bag import ParamBag

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from services.processor_config import ProcessorConfig

_ACT_SUMMARY_PROPERTY: dict[str, object] = {
    "type": "string",
    "description": (
        "A ~3-10 word summary of what this specific tool call does, shown to"
        ' the user as a tooltip (e.g. "Searching for laptops in Malta",'
        ' "Looking up the weather in London").'
    ),
}

FOLLOW_UP_BLOCK = "[follow_up_instruction]\n{text}\n[end:follow_up_instruction]"

UNKNOWN_TOOL = "Unknown tool: {tool_name}"

B = TypeVar("B", default=Any)


class Ability(ABC, Generic[B]):

    DISCOVERABLE: ClassVar[bool] = True

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ()

    CATEGORY: ClassVar[AbilityCategory | None] = None

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {}

    VERBATIM: ClassVar[tuple[str, ...]] = ()

    UNTRUSTED_CONTENT: ClassVar[dict[str, str]] = {}

    CARD_INSTRUCTION: ClassVar[str] = ""

    CARD_TAG_OPTIONAL: ClassVar[bool] = False

    CARD_OBJECT: ClassVar[tuple[str, ...]] = ()

    PARAMS: ClassVar["type[ParamBag] | None"] = None

    NAME: ClassVar[str]

    def __init__(self, mp: "MessageProcessor | None" = None) -> None:
        self.mp = mp
        self.tool_call_id: "int | None" = None

    def bound(self) -> "MessageProcessor":
        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        return mp

    def open_child(self, config: "ProcessorConfig", raw_input: str, **metadata: object) -> "MessageProcessor":
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415
        from services.turn_execution_service import STOP_REASON_PARENT_STOPPED  # noqa: PLC0415

        mp = self.bound()
        child = MessageProcessor.process(
            config,
            raw_input=raw_input,
            metadata={
                "origin": mp.origin,
                "tool_call_id": self.tool_call_id,
                "provider_id": mp.provider_id,
                "thinking_level": mp.thinking_override or mp.thinking_level,
                **metadata,
            },
        )
        if mp.turn_execution_service.should_stop():
            mp.turn_execution_service.cancel_turn(child.channel, child.turn_id, STOP_REASON_PARENT_STOPPED)
        return child

    @abstractmethod
    def get_summary(self) -> str:
        ...

    @abstractmethod
    def get_examples(self) -> list[str]:
        ...

    @abstractmethod
    def get_search_tooltip(self) -> str:
        ...

    def follow_up(self, tr: "ToolResult", action: "str | None") -> str:
        if tr.status != "success":
            return ""
        nudge = self.get_follow_up(tr)
        steer = self.UNTRUSTED_CONTENT.get(action or "", "")
        return f"{nudge}\n\n{steer}".strip() if steer else nudge

    def get_follow_up(self, tr: "ToolResult") -> str:
        return ""

    @abstractmethod
    def get_parameters(self) -> dict[str, object]:
        ...


    @abstractmethod
    def run(self, params: B) -> "ToolResult":
        ...


    @typing.final
    def get_input_schema(self) -> dict[str, object]:
        return {
            "name": self.NAME,
            "description": self.get_summary(),
            "input_schema": self._inject_framework_fields(self.get_parameters()),
        }

    def _inject_framework_fields(self, params: dict[str, object]) -> dict[str, object]:
        schema = copy.deepcopy(params)
        properties = cast("dict[str, object]", schema.setdefault("properties", {}))
        required = cast("list[object]", schema.setdefault("required", []))

        properties["act_summary"] = dict(_ACT_SUMMARY_PROPERTY)
        if "act_summary" not in required:
            required.append("act_summary")

        return schema

    def _append_active(self, names: list[str]) -> None:
        if not names:
            return
        proc = self.mp
        if proc is None:
            return
        active = cast("list[str] | None", getattr(proc, "active_tools", None))
        if active is None:
            return
        for name in names:
            if name not in active:
                active.append(name)

    def classify_action(self, params: dict[str, object]) -> "str | None":
        return None

    @classmethod
    def enrich_rich_payload(cls, payload: dict[str, object], user_id: int) -> dict[str, object]:
        return payload
