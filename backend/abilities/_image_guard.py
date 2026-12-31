# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import os
from typing import TYPE_CHECKING

from abilities._result import ToolResult

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

_UNREADABLE: dict[str, tuple[str, str]] = {
    "image": ("Not an image Chalie can read", "not-an-image"),
    "video": ("Not a video Chalie can read", "not-a-video"),
}


def source_error(
    mp: "MessageProcessor | None", path: str, tool: str, kind: str, readable: bool,
) -> ToolResult | None:
    if not os.path.isfile(path):
        return ToolResult.err(
            f"{kind.capitalize()} file not found: {path}",
            code="not-found",
            hint=f"Check the filepath and ensure the {kind} exists on disk",
        )
    if not readable:
        reason, code = _UNREADABLE[kind]
        return ToolResult.err(f"{reason}: {path}", code=code)
    if mp is None:
        return ToolResult.err(
            f"{tool.capitalize()} needs an active conversation to hand its result to vision.",
            code="no-processor",
            hint=f"call {tool} from inside a turn, not standalone",
        )
    return None


def image_source_error(
    mp: "MessageProcessor | None", path: str, tool: str, *, pdf_ok: bool = False,
) -> ToolResult | None:
    from services.image_description import image_media_type  # noqa: PLC0415
    from services.pdf_image import is_pdf  # noqa: PLC0415

    readable = os.path.isfile(path) and (
        (pdf_ok and is_pdf(path)) or image_media_type(path) is not None
    )
    return source_error(mp, path, tool, "image", readable)


def video_source_error(mp: "MessageProcessor | None", path: str, tool: str) -> ToolResult | None:
    from services.video_media import video_media_type  # noqa: PLC0415

    readable = os.path.isfile(path) and video_media_type(path) is not None
    return source_error(mp, path, tool, "video", readable)


def saved_then_viewed(mp: "MessageProcessor", saved: str, path: str, ask: str) -> ToolResult:
    from abilities.vision import VisionAbility, vision_params  # noqa: PLC0415

    rendered = mp.dispatch_service.dispatch(VisionAbility.NAME, vision_params(mp, path, ask))
    failed = vision_error(rendered)
    if failed is not None:
        return ToolResult.err(
            f"Saved {saved} at {path}, but the look at it failed: {failed}",
            code="vision-failed",
            hint="check the vision provider in the brain interface or try again",
        )
    return ToolResult.ok(f"Saved {saved} at {path}.\n{rendered}")


def vision_error(rendered: str) -> str | None:
    from abilities.vision import VisionAbility  # noqa: PLC0415

    return rendered.strip() if rendered.startswith(f"[{VisionAbility.NAME}(status=error") else None
