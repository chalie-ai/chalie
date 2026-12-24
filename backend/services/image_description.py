# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from configs.enums.policy_channel import PolicyChannel


def image_media_type(path: str) -> str | None:
    from PIL import Image  # noqa: PLC0415

    Image.init()
    try:
        with Image.open(path) as img:
            fmt = img.format or ""
    except OSError:
        return None
    return Image.MIME.get(fmt)


class ImageDescription:
    """Describe an image on disk via the vision provider."""

    def __init__(self, file_path: str, prompt: str, user_id: int) -> None:
        self._file_path = file_path
        self._prompt = prompt
        self._user_id = user_id

    def get_value(self) -> str:
        from configs.channels.vision import VisionConfig  # noqa: PLC0415
        from configs.channels.video import VideoConfig  # noqa: PLC0415
        from services.provider_db_service import ProviderDbService  # noqa: PLC0415
        from services.video_media import video_media_type  # noqa: PLC0415

        video_mime = video_media_type(self._file_path)
        media_type = image_media_type(self._file_path) if video_mime is None else video_mime
        if media_type is None:
            raise RuntimeError("Not an image Chalie can read")
        providers = ProviderDbService()
        supported = (
            (providers.get_video_provider() is not None)
            if video_mime is not None
            else providers.seeing_vision_provider()
        )
        if not supported:
            raise RuntimeError("Vision not supported")
        config_class = VideoConfig if video_mime is not None else VisionConfig
        config = config_class(self._user_id, PolicyChannel.SUBCONSCIOUS)

        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        turn = MessageProcessor.process(
            config,
            raw_input=self._prompt,
            metadata={"image_path": self._file_path, "mime_type": media_type},
        )
        description = turn.result()
        crash = turn.crash_exception
        if crash is not None:
            raise RuntimeError(str(crash.__cause__ or crash)) from crash
        if not description or not description.strip():
            raise RuntimeError("The vision model returned no description")
        return description
