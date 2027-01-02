from __future__ import annotations

from dataclasses import dataclass
from typing import Literal

from services.pdf_image import is_pdf
from services.video_media import video_media_type
from tools.image_preview.sniff import sniff_image

_HEAD_BYTES = 8000

Kind = Literal["image", "pdf", "video", "text", "other"]


@dataclass(frozen=True)
class FileKind:
    """What a file is, judged from its head bytes — never from its extension."""

    kind: Kind

    @classmethod
    def of(cls, path: str) -> FileKind:
        with open(path, "rb") as handle:
            head = handle.read(_HEAD_BYTES)

        mime = sniff_image(head)
        if mime is not None and mime != "image/svg+xml" and (mime != "image/bmp" or b"\x00" in head):
            return cls("image")

        if is_pdf(path):
            return cls("pdf")

        if video_media_type(path) is not None:
            return cls("video")

        if b"\x00" not in head:
            return cls("text")

        return cls("other")
