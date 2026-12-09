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
from contracts.params.zoom_params_bag import ZoomParamsBag

logger = logging.getLogger(__name__)

_ALPHA_MODES = frozenset({"RGBA", "LA", "PA"})
_ASK = "Look at the zoomed image"


def _box(
    x: int, y: int, width: int, height: int, canvas_width: int, canvas_height: int,
) -> tuple[int, int, int, int]:
    left = max(x, 0)
    top = max(y, 0)
    return left, top, min(x + width, canvas_width), min(y + height, canvas_height)


class ZoomAbility(Ability[ZoomParamsBag]):
    """Crop and resize any image on disk, then look at the result with vision."""

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("zoom", "resize", "crop", "enlarge", "shrink image")

    def get_summary(self) -> str:
        return (
            "Use this tool to see an image on disk more closely than the plain view "
            "allows: it crops a pixel area and/or resizes the result to a given "
            "longest side, then reads that new image back to you. Use it to settle "
            "small text, fine detail or a squeezed-down picture."
        )

    def get_examples(self) -> list[str]:
        return [
            "zoom into the top left of this screenshot",
            "crop the serial number out of the photo and read it",
            "enlarge the chart so you can read the axis labels",
            "resize this image to 1000 pixels and describe it",
            "look closer at the middle of the picture",
            "shrink the whole image down and read the caption",
        ]

    def get_search_tooltip(self) -> str:
        return "crop, resize & re-read an image"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.image,)}

    PARAMS: ClassVar[type[ParamBag] | None] = ZoomParamsBag
    NAME: ClassVar[str] = "zoom"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.DELEGATE

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.image: {
                "type": "string",
                "description": (
                    "Absolute filepath to the image file on disk, or to a PDF: a PDF is "
                    "one tall image of its pages stacked top to bottom, and its pixels "
                    "are those of the full-size page map vision described. Every area "
                    "below is measured in pixels of this original file, whatever size "
                    "it was shown to you at."
                ),
            },
            Keys.area: {
                "type": "object",
                "description": (
                    "The part of the image to keep, as a pixel box of the original "
                    "file. Omit it to scale the whole image."
                ),
                "properties": {
                    "x": {"type": "integer", "description": "Left edge, pixels from the left of the image."},
                    "y": {"type": "integer", "description": "Top edge, pixels from the top of the image."},
                    "width": {"type": "integer", "description": "Box width in pixels, greater than 0."},
                    "height": {"type": "integer", "description": "Box height in pixels, greater than 0."},
                },
                "required": ["x", "y", "width", "height"],
            },
            Keys.size: {
                "type": "integer",
                "description": (
                    "Longest side of the saved image in pixels, 1-1000. Defaults to "
                    "1000. The other side follows proportionally; nothing is stretched."
                ),
            },
            Keys.instructions: {
                "type": "string",
                "description": "What to find out about the zoomed image, in natural language.",
            },
        },
        "required": [Keys.image],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ZoomParamsBag) -> ToolResult:
        image_path = params.image

        if not os.path.isfile(image_path):
            return ToolResult.err(
                f"Image file not found: {image_path}",
                code="not-found",
                hint="Check the filepath and ensure the image exists on disk",
            )

        from services.pdf_image import is_pdf  # noqa: PLC0415

        if not is_pdf(image_path):
            from services.image_description import image_media_type  # noqa: PLC0415

            if image_media_type(image_path) is None:
                return ToolResult.err(f"Not an image Chalie can read: {image_path}", code="not-an-image")

        if self.mp is None:
            return ToolResult.err(
                "Zoom needs an active conversation to hand its result to vision.",
                code="no-processor",
                hint="call zoom from inside a turn, not standalone",
            )

        fitted = self._fitted(params)
        if isinstance(fitted, ToolResult):
            return fitted

        rendered = self.mp.dispatch_service.dispatch(VisionAbility.NAME, {
            "image": fitted,
            "instructions": params.instructions or _ASK,
        })
        return ToolResult.ok(f"Saved the zoomed image at {fitted}.\n{rendered}")

    def _fitted(self, params: ZoomParamsBag) -> str | ToolResult:
        from PIL import Image  # noqa: PLC0415
        from services.image_fit import MAX_SIDE, save_fitted  # noqa: PLC0415
        from services.pdf_image import PdfImage, is_pdf  # noqa: PLC0415

        if is_pdf(params.image):
            pdf = PdfImage(params.image)
            area = params.area
            try:
                return pdf.crop(
                    None if area is None else (area.x, area.y, area.width, area.height),
                    params.size or MAX_SIDE,
                )
            except ValueError as exc:
                return ToolResult.err(
                    str(exc),
                    code="bad-area",
                    hint=f"keep the box inside the {pdf.width}×{pdf.height} stacked-page pixels of {params.image}",
                )

        try:
            with Image.open(params.image) as opened:
                canvas = opened.convert(
                    "RGBA" if opened.mode in _ALPHA_MODES or "transparency" in opened.info else "RGB",
                )
            area = params.area
            if area is None:
                box = (0, 0, canvas.width, canvas.height)
            else:
                box = _box(area.x, area.y, area.width, area.height, canvas.width, canvas.height)
                if box[2] <= box[0] or box[3] <= box[1]:
                    return ToolResult.err(
                        f"The area x={area.x} y={area.y} w={area.width} h={area.height} falls outside "
                        f"the {canvas.width}×{canvas.height} pixels of {params.image}.",
                        code="bad-area",
                        hint=f"keep the box inside {canvas.width}×{canvas.height} pixels of the original",
                    )
            region = canvas.crop(box)
            size = min(params.size or MAX_SIDE, MAX_SIDE)
            scale = size / max(1, max(region.width, region.height))
            side = (max(1, round(region.width * scale)), max(1, round(region.height * scale)))
            return save_fitted(region.resize(side, Image.Resampling.LANCZOS))
        except Exception as exc:  # noqa: BLE001
            logger.exception("[ZOOM] failed on %s", params.image)
            return ToolResult.err(
                f"Could not zoom that image; {exc}",
                code="zoom-failed",
                hint="check the file is readable and try again",
            )
