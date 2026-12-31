# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

_AUDIO_BRANDS = frozenset({b"M4A ", b"M4B ", b"M4P ", b"F4A ", b"F4B "})
_IMAGE_BRANDS = frozenset(
    {b"avif", b"avis", b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"mif1", b"msf1"}
)


def _ftyp_brand_type(brand: bytes) -> str | None:
    if brand == b"qt  ":
        return "video/quicktime"
    if brand.startswith((b"3gp", b"3g2")):
        return "video/3gpp"
    if brand in _AUDIO_BRANDS or brand in _IMAGE_BRANDS:
        return None
    return "video/mp4"


def video_media_type(path: str) -> str | None:
    try:
        with open(path, "rb") as fh:
            head = fh.read(1024)
    except (OSError, ValueError):
        return None
    if len(head) >= 12 and head[4:8] == b"ftyp":
        return _ftyp_brand_type(head[8:12])
    if head[:4] == b"\x1a\x45\xdf\xa3":
        return "video/webm" if b"webm" in head[:64] else "video/x-matroska"
    if head[:4] == b"RIFF" and head[8:12] == b"AVI ":
        return "video/x-msvideo"
    if head[:4] == b"\x00\x00\x01\xba":
        return "video/mpeg"
    if head[:4] == b"FLV\x01":
        return "video/x-flv"
    if head[:8] == b"\x30\x26\xb2\x75\x8e\x66\xcf\x11":
        return "video/x-ms-wmv"
    return None
