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
from abilities._image_guard import source_error
from abilities._result import ToolResult
from abilities._vision_impl import (
    UNTRUSTED,
    VisionAgent,
    VisionNative,
    VisionNativeWatched,
    sees_natively,
    watches_video,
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
    if sees_natively(mp) and not watches_video(mp):
        return {Keys.image: image}
    return {Keys.image: image, Keys.instructions: instructions}


def looked_at_video(tool_name: object, params: object) -> bool:
    if tool_name != VisionAbility.NAME or not isinstance(params, dict):
        return False
    image = params.get(Keys.image)
    if not isinstance(image, str):
        return False
    return video_media_type(image) is not None


class VisionAbility(Ability[VisionParamsBag]):
    """Thin router over the two vision tools; the caller's own sight picks one."""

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

    _impl: VisionNative | VisionAgent

    def __init__(self, mp: "MessageProcessor | None" = None) -> None:
        super().__init__(mp)
        if sees_natively(mp):
            self._impl = VisionNativeWatched() if watches_video(mp) else VisionNative()
        else:
            self._impl = VisionAgent()
        vars(self)["ACTION_REQUIRED"] = self._impl.ACTION_REQUIRED

    def get_summary(self) -> str:
        return self._impl.SUMMARY

    def get_examples(self) -> list[str]:
        return self._impl.EXAMPLES

    def get_search_tooltip(self) -> str:
        return "read & see image or video contents"

    def get_parameters(self) -> dict[str, object]:
        return self._impl.PARAMETERS

    def run(self, params: VisionParamsBag) -> ToolResult:
        source = Viewable.of(params.image)
        guarded = source_error(self.mp, params.image, self.NAME, "image", source is not None)
        if guarded is not None:
            return guarded
        source = cast("Viewable", source)
        native = cast("MessageProcessor", self.mp).file_limit(source.kind) > 0
        sight = VisionNative() if native else VisionAgent()
        return sight.look(self, source, params.instructions)
