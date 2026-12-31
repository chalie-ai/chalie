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


def image_source_error(
    mp: "MessageProcessor | None", path: str, tool: str, *, pdf_ok: bool = False,
) -> ToolResult | None:
    from services.image_description import image_media_type  # noqa: PLC0415
    from services.pdf_image import is_pdf  # noqa: PLC0415

    if not os.path.isfile(path):
        return ToolResult.err(
            f"Image file not found: {path}",
            code="not-found",
            hint="Check the filepath and ensure the image exists on disk",
        )
    if not pdf_ok or not is_pdf(path):
        if image_media_type(path) is None:
            return ToolResult.err(f"Not an image Chalie can read: {path}", code="not-an-image")
    if mp is None:
        return ToolResult.err(
            f"{tool.capitalize()} needs an active conversation to hand its result to vision.",
            code="no-processor",
            hint=f"call {tool} from inside a turn, not standalone",
        )
    return None


def vision_error(rendered: str) -> str | None:
    from abilities.vision import VisionAbility  # noqa: PLC0415
    from services.dispatch_service import DispatchService  # noqa: PLC0415

    return rendered.strip() if DispatchService.failed(VisionAbility.NAME, rendered) else None
