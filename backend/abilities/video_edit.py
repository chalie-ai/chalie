# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import logging
from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._image_guard import video_source_error, vision_error
from abilities._result import ToolResult
from abilities.vision import VisionAbility, vision_params
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.video_edit_params_bag import VideoEditParamsBag

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_ASK = "Look at the edited video"


class VideoEditAbility(Ability[VideoEditParamsBag]):
    """Make a lighter copy of a video on disk, then look at the result with vision."""

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "edit video", "shrink video", "speed up video", "mute video",
        "lower video frame rate",
    )

    def get_summary(self) -> str:
        return (
            "Use this tool to make a lighter copy of a video on disk — fewer frames "
            "per second, a smaller picture, faster playback or no sound — and view "
            "the result."
        )

    def get_examples(self) -> list[str]:
        return [
            "make this video smaller so it can be viewed",
            "drop the video to 5 frames per second",
            "speed the recording up four times and watch it",
            "remove the sound from this video",
            "scale the video down to 480 pixels",
            "make a lighter copy of the clip and describe it",
        ]

    def get_search_tooltip(self) -> str:
        return "make a lighter copy of a video & view it"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.video,)}

    PARAMS: ClassVar[type[ParamBag] | None] = VideoEditParamsBag
    NAME: ClassVar[str] = "video_edit"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.video: {
                "type": "string",
                "description": "Absolute filepath to the video file on disk.",
            },
            Keys.fps: {
                "type": "integer",
                "description": "Frames per second of the saved video.",
            },
            Keys.size: {
                "type": "integer",
                "description": (
                    "Longest side of the saved video in pixels. The other side "
                    "follows proportionally; nothing is stretched."
                ),
            },
            Keys.speed: {
                "type": "number",
                "description": "Playback speed: 2 plays twice as fast.",
            },
            Keys.mute: {
                "type": "boolean",
                "description": "true drops the sound.",
            },
            Keys.instructions: {
                "type": "string",
                "description": "What to find out about the edited video, in natural language.",
            },
        },
        "required": [Keys.video],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: VideoEditParamsBag) -> ToolResult:
        guarded = video_source_error(self.mp, params.video, self.NAME)
        if guarded is not None:
            return guarded
        mp = cast("MessageProcessor", self.mp)

        try:
            from services.video_editor import VideoEditor  # noqa: PLC0415

            copy = VideoEditor(
                params.video, mp.turn_execution_service.should_stop,
            ).lighten(params.fps, params.size, params.speed, params.mute)
        except Exception as exc:  # noqa: BLE001
            logger.exception("[VIDEO_EDIT] failed on %s", params.video)
            return ToolResult.err(
                f"Could not edit that video; {exc}",
                code="edit-failed",
                hint="check the file is readable and try again",
            )

        rendered = mp.dispatch_service.dispatch(
            VisionAbility.NAME, vision_params(mp, copy, params.instructions or _ASK),
        )
        failed = vision_error(rendered)
        if failed is not None:
            return ToolResult.err(
                f"Saved the edited video at {copy}, but the look at it failed: {failed}",
                code="vision-failed",
                hint="check the vision provider in the brain interface or try again",
            )
        return ToolResult.ok(f"Saved the edited video at {copy}.\n{rendered}")
