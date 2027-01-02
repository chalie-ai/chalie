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
from abilities._vision_impl import (
    NATIVE,
    UNTRUSTED,
    ask_vision_agent,
    attach_to_next_step,
    wording_for,
)
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.vision_params_bag import VisionParamsBag
from services.video_media import video_media_type
from services.viewable import Viewable

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


def vision_params(
    mp: "MessageProcessor | None", image: str, instructions: str
) -> dict[str, object]:
    if wording_for(mp) is NATIVE:
        return {Keys.image: image}
    return {Keys.image: image, Keys.instructions: instructions}


def looked_at_video(tool_name: str, params: dict[str, object]) -> bool:
    image = params.get(Keys.image)
    return tool_name == VisionAbility.NAME and isinstance(image, str) and video_media_type(image) is not None


class VisionAbility(Ability[VisionParamsBag]):
    """Looks at an image or video: with the caller's own eyes, or through the vision agent."""

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "see image",
        "describe image",
        "analyze image",
        "look at image",
        "watch video",
    )

    PARAMS: ClassVar[type[ParamBag] | None] = VisionParamsBag
    NAME: ClassVar[str] = "vision"
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.image, Keys.instructions)}
    UNTRUSTED_CONTENT: ClassVar[dict[str, str]] = UNTRUSTED
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    def __init__(self, mp: "MessageProcessor | None" = None) -> None:
        super().__init__(mp)
        self._wording = wording_for(mp)
        vars(self)["ACTION_REQUIRED"] = self._wording.action_required

    def get_summary(self) -> str:
        from abilities.zoom import ZoomAbility  # noqa: PLC0415

        return self._wording.summary.format(zoom=ZoomAbility.NAME)

    def get_examples(self) -> list[str]:
        return self._wording.examples

    def get_search_tooltip(self) -> str:
        return "read & see image or video contents"

    def get_parameters(self) -> dict[str, object]:
        return self._wording.parameters

    def run(self, params: VisionParamsBag) -> ToolResult:
        from abilities._media_guard import source_error  # noqa: PLC0415

        source = Viewable.of(params.image)
        guarded = source_error(self.mp, params.image, self.NAME, "image", source is not None)
        if guarded is not None:
            return guarded
        source = cast("Viewable", source)
        if cast("MessageProcessor", self.mp).file_limit(source.kind) > 0:
            return attach_to_next_step(self, source)
        return ask_vision_agent(self, source, params.instructions)
