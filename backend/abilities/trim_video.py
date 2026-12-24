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
from contracts.params.trim_video_params_bag import TrimVideoParamsBag
from exceptions import NothingEncoded

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_ASK = "Look at the clip"


class TrimVideoAbility(Ability[TrimVideoParamsBag]):
    """Cut a video on disk down to a time range, then look at the clip with vision."""

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "trim video", "cut video", "clip video", "shorten video",
    )

    def get_summary(self) -> str:
        return (
            "Use this tool to cut a video on disk down to the part between two times "
            "and view the clip."
        )

    def get_examples(self) -> list[str]:
        return [
            "cut the first ten seconds out of this video",
            "trim the video to the part from 1:30 to 2:00",
            "clip the last minute of the recording and watch it",
            "shorten this video to the middle section",
            "watch only seconds 20 to 45 of the video",
            "cut the video down so it can be viewed",
        ]

    def get_search_tooltip(self) -> str:
        return "cut a clip out of a video & view it"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "": (Keys.video, Keys.start, Keys.end),
    }

    PARAMS: ClassVar[type[ParamBag] | None] = TrimVideoParamsBag
    NAME: ClassVar[str] = "trim_video"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.video: {
                "type": "string",
                "description": "Absolute filepath to the video file on disk.",
            },
            Keys.start: {
                "type": "string",
                "description": "Where the clip starts: seconds, or mm:ss or hh:mm:ss.",
            },
            Keys.end: {
                "type": "string",
                "description": "Where the clip ends, in the same form.",
            },
            Keys.instructions: {
                "type": "string",
                "description": "What to find out about the clip, in natural language.",
            },
        },
        "required": [Keys.video, Keys.start, Keys.end],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: TrimVideoParamsBag) -> ToolResult:
        guarded = video_source_error(self.mp, params.video, self.NAME)
        if guarded is not None:
            return guarded
        mp = cast("MessageProcessor", self.mp)

        try:
            from services.video_editor import VideoEditor  # noqa: PLC0415

            clip = VideoEditor(params.video, mp.turn_execution_service.should_stop).trim(
                params.start, params.end
            )
        except NothingEncoded:
            return ToolResult.err(
                f"No part of the video lies between {params.start:g} and "
                f"{params.end:g} seconds.",
                code="empty-clip",
            )
        except Exception as exc:  # noqa: BLE001
            logger.exception("[TRIM_VIDEO] failed on %s", params.video)
            return ToolResult.err(
                f"Could not cut that video; {exc}",
                code="trim-failed",
                hint="check the file is readable and try again",
            )

        rendered = mp.dispatch_service.dispatch(
            VisionAbility.NAME, vision_params(mp, clip, params.instructions or _ASK),
        )
        failed = vision_error(rendered)
        if failed is not None:
            return ToolResult.err(
                f"Saved the clip at {clip}, but the look at it failed: {failed}",
                code="vision-failed",
                hint="check the vision provider in the brain interface or try again",
            )
        return ToolResult.ok(f"Saved the clip at {clip}.\n{rendered}")
