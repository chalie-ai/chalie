# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import logging
import os
from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.vision import VisionAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.rotate_params_bag import RotateParamsBag

logger = logging.getLogger(__name__)

_ALPHA_MODES = frozenset({"RGBA", "LA", "PA"})
_ASK = "Look at the rotated image"


class RotateAbility(Ability[RotateParamsBag]):
    """Turn any image on disk clockwise, then look at the result with vision."""

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "rotate", "turn image", "flip image sideways", "straighten photo", "image upside down",
    )

    def get_summary(self) -> str:
        return (
            "Use this tool to rotate an image on disk by any number of degrees "
            "clockwise, then read the turned image back to you. Use it when a photo, "
            "scan or screenshot is sideways or upside down and cannot be read as is."
        )

    def get_examples(self) -> list[str]:
        return [
            "rotate this photo 90 degrees",
            "the scanned page is upside down, read it",
            "turn the screenshot sideways and read the text",
            "rotate the image 45 degrees clockwise",
            "straighten this picture and describe it",
            "flip this image 180 degrees",
        ]

    def get_search_tooltip(self) -> str:
        return "turn an image & re-read it"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.image, Keys.degrees)}

    PARAMS: ClassVar[type[ParamBag] | None] = RotateParamsBag
    NAME: ClassVar[str] = "rotate"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.image: {
                "type": "string",
                "description": "Absolute filepath to the image file on disk.",
            },
            Keys.degrees: {
                "type": "number",
                "description": (
                    "How far to turn the image clockwise, in degrees: 90 tips it a "
                    "quarter turn right, 180 turns it upside down, -90 a quarter turn "
                    "left. Any number is accepted."
                ),
            },
            Keys.instructions: {
                "type": "string",
                "description": "What to find out about the rotated image, in natural language.",
            },
        },
        "required": [Keys.image, Keys.degrees],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: RotateParamsBag) -> ToolResult:
        image_path = params.image

        if not os.path.isfile(image_path):
            return ToolResult.err(
                f"Image file not found: {image_path}",
                code="not-found",
                hint="Check the filepath and ensure the image exists on disk",
            )

        from services.image_description import image_media_type  # noqa: PLC0415

        if image_media_type(image_path) is None:
            return ToolResult.err(f"Not an image Chalie can read: {image_path}", code="not-an-image")

        if self.mp is None:
            return ToolResult.err(
                "Rotate needs an active conversation to hand its result to vision.",
                code="no-processor",
                hint="call rotate from inside a turn, not standalone",
            )

        try:
            turned = self._turned(params)
        except Exception as exc:  # noqa: BLE001
            logger.exception("[ROTATE] failed on %s", image_path)
            return ToolResult.err(
                f"Could not rotate that image; {exc}",
                code="rotate-failed",
                hint="check the file is readable and try again",
            )

        rendered = self.mp.dispatch_service.dispatch(VisionAbility.NAME, {
            "image": turned,
            "instructions": params.instructions or _ASK,
        })
        return ToolResult.ok(f"Saved the rotated image at {turned}.\n{rendered}")

    def _turned(self, params: RotateParamsBag) -> str:
        from PIL import Image  # noqa: PLC0415
        from services.image_fit import save_fitted  # noqa: PLC0415

        with Image.open(params.image) as opened:
            canvas = opened.convert(
                "RGBA" if opened.mode in _ALPHA_MODES or "transparency" in opened.info else "RGB",
            )
        backdrop = (0, 0, 0, 0) if canvas.mode == "RGBA" else (255, 255, 255)
        return save_fitted(
            canvas.rotate(
                -params.degrees,
                resample=Image.Resampling.BICUBIC,
                expand=True,
                fillcolor=backdrop,
            ),
        )
