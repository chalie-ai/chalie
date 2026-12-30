from __future__ import annotations

import base64
import os
from typing import IO, cast


def from_path(path: str, mime_type: str) -> dict[str, object]:
    if mime_type.startswith("video/"):
        return {"file": open(path, "rb"), "mime_type": mime_type}
    with open(path, "rb") as fh:
        return {"data": base64.b64encode(fh.read()).decode(), "mime_type": mime_type}


def from_bytes(data: bytes, mime_type: str) -> dict[str, object]:
    return {"data": base64.b64encode(data).decode(), "mime_type": mime_type}


def is_video(payload: dict[str, object]) -> bool:
    return str(payload.get("mime_type", "")).startswith("video/")


def encoded(payload: dict[str, object]) -> str:
    handle = cast(IO[bytes], payload["file"])
    handle.seek(0)
    return base64.b64encode(handle.read()).decode()


def upload_name(payload: dict[str, object]) -> str:
    handle = cast(IO[bytes], payload["file"])
    return "video" + os.path.splitext(str(getattr(handle, "name", "")))[1]
