# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from dataclasses import dataclass

from services.image_description import image_media_type
from services.image_fit import MAX_SIDE, fit
from services.pdf_image import PdfImage, is_pdf
from services.video_media import video_media_type

_FIT_NOTE = (
    " The original at {path} is {width}×{height} pixels; you see it shrunk to "
    "{shown_width}×{shown_height}. Use {zoom} to look closer at any area: its area is in "
    "the original's pixels, so multiply positions you see by {scale:.2f}."
)
_SIDEWAYS = frozenset({5, 6, 7, 8})


@dataclass(frozen=True)
class Viewable:
    """A file that can be looked at: an image, a PDF seen as one image, or a video."""

    path: str
    kind: str
    mime: str
    is_pdf: bool = False
    note: str = ""

    @classmethod
    def of(cls, path: str) -> Viewable | None:
        video = video_media_type(path)
        if video is not None:
            return cls(path, "video", video)
        if is_pdf(path):
            return cls(path, "image", "application/pdf", is_pdf=True)
        image = image_media_type(path)
        return cls(path, "image", image) if image is not None else None

    def fitted(self) -> Viewable:
        if self.kind == "video":
            return self

        from abilities.zoom import ZoomAbility  # noqa: PLC0415

        if self.is_pdf:
            pdf = PdfImage(self.path)
            return self._shown_as(
                pdf.overview(),
                f" {pdf.describe()} Use {ZoomAbility.NAME} with an area in these pixels to read any page or region.",
            )
        shown = fit(self.path)
        return self if shown == self.path else self._shown_as(shown, _shrunk(self.path, shown, ZoomAbility.NAME))

    def _shown_as(self, path: str, note: str) -> Viewable:
        return Viewable(path, self.kind, image_media_type(path) or self.mime, note=note)


def _shrunk(path: str, shown: str, zoom: str) -> str:
    from PIL import Image  # noqa: PLC0415

    with Image.open(path) as original:
        width, height = original.size
        if original.getexif().get(0x0112) in _SIDEWAYS:
            width, height = height, width
    if width <= MAX_SIDE and height <= MAX_SIDE:
        return ""
    with Image.open(shown) as fitted:
        shown_width, shown_height = fitted.size
    return _FIT_NOTE.format(
        path=path,
        zoom=zoom,
        width=width,
        height=height,
        shown_width=shown_width,
        shown_height=shown_height,
        scale=width / shown_width,
    )
