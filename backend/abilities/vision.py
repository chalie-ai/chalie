# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities._vision_impl import VisionAgent, VisionNative, sees_natively
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.vision_params_bag import VisionAgentParamsBag, VisionNativeParamsBag

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

VisionParams = VisionNativeParamsBag | VisionAgentParamsBag


def vision_params(
    mp: "MessageProcessor | None", image: str, instructions: str
) -> dict[str, object]:
    if sees_natively(mp):
        return {Keys.image: image}
    return {Keys.image: image, Keys.instructions: instructions}


class VisionAbility(Ability[VisionParams]):
    """Thin router over the two vision tools; the caller's own sight picks one."""

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("see image", "describe image", "analyze image", "look at image")

    PARAMS: ClassVar[type[ParamBag] | None] = VisionAgentParamsBag
    NAME: ClassVar[str] = "vision"
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.image, Keys.instructions)}
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    _impl: VisionNative | VisionAgent

    def __init__(self, mp: "MessageProcessor | None" = None) -> None:
        super().__init__(mp)
        self._impl = VisionNative(mp) if sees_natively(mp) else VisionAgent(mp)
        vars(self)["PARAMS"] = self._impl.PARAMS
        vars(self)["ACTION_REQUIRED"] = self._impl.ACTION_REQUIRED

    def get_summary(self) -> str:
        return self._impl.get_summary()

    def get_examples(self) -> list[str]:
        return self._impl.get_examples()

    def get_search_tooltip(self) -> str:
        return self._impl.get_search_tooltip()

    def get_parameters(self) -> dict[str, object]:
        return self._impl.get_parameters()

    def follow_up(self, tr: ToolResult, action: str | None) -> str:
        return self._impl.follow_up(tr, action)

    def run(self, params: VisionParams) -> ToolResult:
        self._impl.tool_call_id = self.tool_call_id
        self._impl.telemetry = self.telemetry
        return cast("Ability[VisionParams]", self._impl).run(params)
