# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities._vision_impl import VisionAgent, VisionNative, VisionNativeWatched, sees_natively, video_worded, watches_video
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.vision_params_bag import VisionParamsBag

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
    from services.video_media import video_media_type  # noqa: PLC0415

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
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    _impl: VisionNative | VisionAgent

    def __init__(self, mp: "MessageProcessor | None" = None) -> None:
        super().__init__(mp)
        if sees_natively(mp):
            self._impl = VisionNativeWatched(mp) if watches_video(mp) else VisionNative(mp)
        else:
            self._impl = VisionAgent(mp)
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

    def run(self, params: VisionParamsBag) -> ToolResult:
        from services.video_media import video_media_type  # noqa: PLC0415

        video = video_media_type(params.image) is not None
        mp = self.mp
        native = mp is not None and (mp.video_limit() if video else mp.image_limit()) > 0
        impl = self._impl
        if native != isinstance(impl, VisionNative):
            impl = VisionNative(mp) if native else VisionAgent(mp)
        impl.tool_call_id = self.tool_call_id
        result = impl.run(params)
        return video_worded(result, params.image) if video else result