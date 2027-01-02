from __future__ import annotations

import base64
import os
from typing import IO, cast


def from_path(path: str, mime_type: str) -> dict[str, object]:
    if _is_video_type(mime_type):
        return {"file": open(path, "rb"), "mime_type": mime_type}
    with open(path, "rb") as image:
        return from_bytes(image.read(), mime_type)


def from_bytes(data: bytes, mime_type: str) -> dict[str, object]:
    return {"data": base64.b64encode(data).decode(), "mime_type": mime_type}


def is_video(payload: dict[str, object]) -> bool:
    return _is_video_type(str(payload["mime_type"]))


def _is_video_type(mime_type: str) -> bool:
    return mime_type.startswith("video/")


def video_data_url(payload: dict[str, object]) -> str:
    _, video = video_file(payload)
    return f"data:{payload['mime_type']};base64,{base64.b64encode(video.read()).decode()}"


def video_file(payload: dict[str, object]) -> tuple[str, IO[bytes]]:
    video = cast("IO[bytes]", payload["file"])
    video.seek(0)
    return "video" + os.path.splitext(video.name)[1], video
