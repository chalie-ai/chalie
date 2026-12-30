from __future__ import annotations

from typing import cast

import pypdfium2 as pdfium
from PIL import Image

from abilities.zoom import ZoomAbility
from services.image_fit import MAX_SIDE, save_fitted

FULL_SCALE = 150 / 72
MAX_UPSCALE = 4.0


def is_pdf(path: str) -> bool:
    try:
        with open(path, "rb") as handle:
            return handle.read(5) == b"%PDF-"
    except OSError:
        return False


class PdfImage:
    """A PDF seen as one tall virtual image: its pages stacked top to bottom at 150 dpi."""

    def __init__(self, path: str) -> None:
        self.path = path
        self.sizes: list[tuple[int, int]] = []
        self.tops: list[int] = []
        top = 0
        with pdfium.PdfDocument(path) as document:
            for index in range(len(document)):
                page = document[index]
                try:
                    width_pt, height_pt = page.get_size()
                finally:
                    page.close()
                size = (round(width_pt * FULL_SCALE), round(height_pt * FULL_SCALE))
                self.sizes.append(size)
                self.tops.append(top)
                top += size[1]
        self.width = max((width for width, _ in self.sizes), default=0)
        self.height = top

    def overview(self) -> str:
        scale = min(1.0, MAX_SIDE / max(1, self.width), MAX_SIDE / max(1, self.height))
        canvas = Image.new(
            "RGB",
            (max(1, round(self.width * scale)), max(1, round(self.height * scale))),
            "white",
        )
        with pdfium.PdfDocument(self.path) as document:
            for index, ((_, height), top) in enumerate(zip(self.sizes, self.tops)):
                if height * scale < 1:
                    continue
                canvas.paste(self._render(document, index, FULL_SCALE * scale), (0, round(top * scale)))
        return save_fitted(canvas)

    def crop(self, area: tuple[int, int, int, int] | None, size: int) -> str:
        if area is None:
            return self.overview()
        x, y, width, height = area
        left, top = max(x, 0), max(y, 0)
        right, bottom = min(x + width, self.width), min(y + height, self.height)
        if right <= left or bottom <= top:
            raise ValueError(
                f"The area x={x} y={y} w={width} h={height} falls outside the "
                f"{self.width}×{self.height} pixels of {self.path}.",
            )
        area_width, area_height = right - left, bottom - top
        scale = min(MAX_UPSCALE, min(size, MAX_SIDE) / max(area_width, area_height))
        canvas = Image.new(
            "RGB",
            (max(1, round(area_width * scale)), max(1, round(area_height * scale))),
            "white",
        )
        with pdfium.PdfDocument(self.path) as document:
            for index, ((_, page_height), page_top) in enumerate(zip(self.sizes, self.tops)):
                if page_top >= bottom or page_top + page_height <= top or page_height * scale < 1:
                    continue
                canvas.paste(
                    self._render(document, index, FULL_SCALE * scale),
                    (-round(left * scale), round((page_top - top) * scale)),
                )
        return save_fitted(canvas)

    def describe(self) -> str:
        parts = [
            f"This PDF is one tall image of {len(self.sizes)} pages, {self.width}×{self.height} px "
            "at full size, pages stacked top to bottom.",
        ]
        start = 0
        for end in range(1, len(self.sizes) + 1):
            if end < len(self.sizes) and self.sizes[end] == self.sizes[start]:
                continue
            first, last = start + 1, end
            width, height = self.sizes[start]
            if first == last:
                parts.append(f"Page {first}: {width}×{height} px at y={self.tops[start]}.")
            else:
                parts.append(
                    f"Pages {first}–{last}: {width}×{height} px each, page {first} starting at y={self.tops[start]}.",
                )
            start = end
        parts.append(f"Use {ZoomAbility.NAME} with an area in these pixels to read any page or region.")
        return " ".join(parts)

    def _render(self, document: pdfium.PdfDocument, index: int, scale: float) -> Image.Image:
        page = document[index]
        try:
            return cast(Image.Image, page.render(scale=scale).to_pil())
        finally:
            page.close()
