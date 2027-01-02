# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING

from configs.enums.policy_channel import PolicyChannel
from exceptions import ProviderError

if TYPE_CHECKING:
    from services.viewable import Viewable


def image_media_type(path: str) -> str | None:
    from PIL import Image  # noqa: PLC0415

    Image.init()
    try:
        with Image.open(path) as img:
            fmt = img.format or ""
    except OSError:
        return None
    return Image.MIME.get(fmt)


def describe(source: "Viewable", prompt: str, user_id: int) -> str:
    from configs.channels.video import VideoConfig  # noqa: PLC0415
    from configs.channels.vision import VisionConfig  # noqa: PLC0415
    from controllers.message_processor import MessageProcessor  # noqa: PLC0415

    config_class = VideoConfig if source.kind == "video" else VisionConfig
    turn = MessageProcessor.process(
        config_class(user_id, PolicyChannel.SUBCONSCIOUS),
        raw_input=prompt,
        metadata={"image_path": source.path, "mime_type": source.mime},
    )
    description = turn.result()
    if isinstance(turn.crash_exception, ProviderError):
        raise turn.crash_exception
    if not description or not description.strip():
        raise RuntimeError("The vision model returned no description")
    return description
